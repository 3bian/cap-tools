#!/usr/bin/env python3
# Copyright 3bian Limited and Contributors.
# SPDX-License-Identifier: MIT
"""Userspace NAT/DHCP/DNS/UDP/TCP bridge for cap-riscv VirtIO-net (`--device ethernet`).

Speaks cap-riscv's line-delimited message protocol over stdin/stdout so any
guest with a VirtIO-net driver (CHERIoT network-stack, Linux, CheriBSD, Zephyr)
can reach the host network and internet without root privileges or TAP devices.

Usage with cap-riscv:
  cap-riscv ... \\
    --device ethernet,at=0x10001000,interrupt=2,io=program:python3\\ examples/cap-riscv/net-bridge.py
"""

import argparse
import errno
import os
import re
import select
import socket
import struct
import sys
import time

ETH_P_IP = 0x0800
ETH_P_ARP = 0x0806
IP_PROTO_ICMP = 1
IP_PROTO_TCP = 6
IP_PROTO_UDP = 17

DHCP_MAGIC = b"\x63\x82\x53\x63"
UDP_IDLE_SECONDS = 60.0
TCP_IDLE_SECONDS = 120.0
TCP_MSS = 1400


def ip_bytes(text: str) -> bytes:
    return socket.inet_aton(text)


def ip_str(raw: bytes) -> str:
    return socket.inet_ntoa(raw)


def mac_bytes(text: str) -> bytes:
    return bytes(int(p, 16) for p in text.split(":"))


def checksum16(data: bytes) -> int:
    if len(data) & 1:
        data += b"\x00"
    total = 0
    for i in range(0, len(data), 2):
        total += (data[i] << 8) | data[i + 1]
    while total >> 16:
        total = (total & 0xFFFF) + (total >> 16)
    return (~total) & 0xFFFF


def transport_checksum(src_ip: bytes, dst_ip: bytes, proto: int, payload: bytes) -> int:
    pseudo = src_ip + dst_ip + struct.pack("!BBH", 0, proto, len(payload))
    return checksum16(pseudo + payload)


def read_host_dns(default_dns: str) -> str:
    try:
        with open("/etc/resolv.conf", "r", encoding="utf-8", errors="ignore") as f:
            for line in f:
                line = line.strip()
                if not line or line.startswith("#"):
                    continue
                parts = line.split()
                if len(parts) >= 2 and parts[0] == "nameserver":
                    candidate = parts[1]
                    try:
                        socket.inet_aton(candidate)
                        return candidate
                    except OSError:
                        continue
    except OSError:
        pass
    return default_dns


FRAME_RE = re.compile(r"\(byte-array \[([^\]]*)\]\)")


def parse_frame_line(line: str):
    if " frame " not in line:
        return None
    m = FRAME_RE.search(line)
    if not m:
        return None
    body = m.group(1).strip()
    if not body:
        return b""
    return bytes(int(tok) & 0xFF for tok in body.split())


def format_frame_line(channel: str, frame: bytes) -> str:
    return f"(msg nil {channel} frame {{:bytes (byte-array [{' '.join(str(b) for b in frame)}])}})\n"


class TcpFlow:
    def __init__(self, key, sock: socket.socket, guest_seq: int):
        self.key = key  # (guest_port, dst_ip_bytes, dst_port)
        self.sock = sock
        self.connecting = True
        self.connected = False
        self.host_seq = int(time.monotonic() * 100000) & 0xFFFFFFFF
        self.guest_ack = (guest_seq + 1) & 0xFFFFFFFF
        self.last_active = time.monotonic()
        self.fin_sent = False


class NetBridge:
    def __init__(
        self,
        channel: str,
        guest_ip: str,
        gateway_ip: str,
        gateway_mac: str,
        upstream_dns: str,
        verbose: bool,
        local_sntp: bool = False,
    ):
        self.channel = channel
        self.guest_ip = ip_bytes(guest_ip)
        self.gateway_ip = ip_bytes(gateway_ip)
        self.gateway_mac = mac_bytes(gateway_mac)
        self.guest_mac = mac_bytes("52:54:00:12:34:56")
        self.upstream_dns = upstream_dns
        self.verbose = verbose
        self.local_sntp = local_sntp
        self.ip_id = 1
        # UDP flows: (guest_port, dst_ip, dst_port) -> (sock, last_active)
        self.udp_flows = {}
        self.sock_to_udp = {}
        # TCP flows: (guest_port, dst_ip, dst_port) -> TcpFlow
        self.tcp_flows = {}
        self.sock_to_tcp = {}

    def log(self, msg: str):
        if self.verbose:
            sys.stderr.write(f"[net-bridge] {msg}\n")
            sys.stderr.flush()

    def send_eth(self, dst_mac: bytes, ethertype: int, payload: bytes):
        frame = dst_mac + self.gateway_mac + struct.pack("!H", ethertype) + payload
        if len(frame) < 60:
            frame += b"\x00" * (60 - len(frame))
        sys.stdout.write(format_frame_line(self.channel, frame))
        sys.stdout.flush()

    def send_ipv4(self, dst_mac: bytes, src_ip: bytes, dst_ip: bytes, proto: int, payload: bytes):
        total_len = 20 + len(payload)
        ident = self.ip_id & 0xFFFF
        self.ip_id += 1
        hdr = struct.pack(
            "!BBHHHBBH4s4s",
            0x45,
            0,
            total_len,
            ident,
            0x4000,
            64,
            proto,
            0,
            src_ip,
            dst_ip,
        )
        csum = checksum16(hdr)
        hdr = struct.pack(
            "!BBHHHBBH4s4s",
            0x45,
            0,
            total_len,
            ident,
            0x4000,
            64,
            proto,
            csum,
            src_ip,
            dst_ip,
        )
        self.send_eth(dst_mac, ETH_P_IP, hdr + payload)

    def send_udp(
        self,
        dst_mac: bytes,
        src_ip: bytes,
        src_port: int,
        dst_ip: bytes,
        dst_port: int,
        data: bytes,
    ):
        udp_len = 8 + len(data)
        udp_hdr = struct.pack("!HHHH", src_port, dst_port, udp_len, 0)
        csum = transport_checksum(src_ip, dst_ip, IP_PROTO_UDP, udp_hdr + data)
        if csum == 0:
            csum = 0xFFFF
        udp_hdr = struct.pack("!HHHH", src_port, dst_port, udp_len, csum)
        self.send_ipv4(dst_mac, src_ip, dst_ip, IP_PROTO_UDP, udp_hdr + data)

    def send_tcp(
        self,
        flow: TcpFlow,
        flags: int,
        data: bytes = b"",
        options: bytes = b"",
    ):
        guest_port, remote_ip, remote_port = flow.key
        hdr_len = 20 + len(options)
        offset_field = (hdr_len // 4) << 4
        tcp_hdr = struct.pack(
            "!HHLLBBHHH",
            remote_port,
            guest_port,
            flow.host_seq & 0xFFFFFFFF,
            flow.guest_ack & 0xFFFFFFFF,
            offset_field,
            flags,
            32768,
            0,
            0,
        )
        pkt = tcp_hdr + options + data
        csum = transport_checksum(remote_ip, self.guest_ip, IP_PROTO_TCP, pkt)
        tcp_hdr = struct.pack(
            "!HHLLBBHHH",
            remote_port,
            guest_port,
            flow.host_seq & 0xFFFFFFFF,
            flow.guest_ack & 0xFFFFFFFF,
            offset_field,
            flags,
            32768,
            csum,
            0,
        )
        self.send_ipv4(self.guest_mac, remote_ip, self.guest_ip, IP_PROTO_TCP, tcp_hdr + options + data)

    def handle_frame(self, frame: bytes):
        if len(frame) < 14:
            return
        src_mac = frame[6:12]
        if src_mac != b"\x00\x00\x00\x00\x00\x00" and (src_mac[0] & 1) == 0:
            self.guest_mac = src_mac
        ethertype = struct.unpack("!H", frame[12:14])[0]
        payload = frame[14:]
        if ethertype == ETH_P_ARP:
            self.handle_arp(payload)
        elif ethertype == ETH_P_IP:
            self.handle_ipv4(payload)

    def handle_arp(self, payload: bytes):
        if len(payload) < 28:
            return
        htype, ptype, hlen, plen, oper = struct.unpack("!HHBBH", payload[:8])
        if htype != 1 or ptype != ETH_P_IP or hlen != 6 or plen != 4 or oper != 1:
            return
        sha = payload[8:14]
        spa = payload[14:18]
        tpa = payload[24:28]
        if tpa == self.guest_ip:
            return
        self.log(f"ARP request for {ip_str(tpa)} from {ip_str(spa)}")
        reply = struct.pack("!HHBBH", 1, ETH_P_IP, 6, 4, 2)
        reply += self.gateway_mac + tpa + sha + spa
        self.send_eth(sha, ETH_P_ARP, reply)

    def handle_ipv4(self, pkt: bytes):
        if len(pkt) < 20:
            return
        ver_ihl = pkt[0]
        if (ver_ihl >> 4) != 4:
            return
        ihl = (ver_ihl & 0x0F) * 4
        total_len = struct.unpack("!H", pkt[2:4])[0]
        if ihl < 20 or total_len < ihl or total_len > len(pkt):
            return
        proto = pkt[9]
        src_ip = pkt[12:16]
        dst_ip = pkt[16:20]
        body = pkt[ihl:total_len]
        if proto == IP_PROTO_ICMP:
            self.handle_icmp(src_ip, dst_ip, body)
        elif proto == IP_PROTO_UDP:
            self.handle_udp(src_ip, dst_ip, body)
        elif proto == IP_PROTO_TCP:
            self.handle_tcp(src_ip, dst_ip, body)

    def handle_icmp(self, src_ip: bytes, dst_ip: bytes, body: bytes):
        if len(body) < 8 or body[0] != 8:
            return
        reply = b"\x00\x00\x00\x00" + body[4:]
        csum = checksum16(reply)
        reply = struct.pack("!BBH", 0, 0, csum) + body[4:]
        self.send_ipv4(self.guest_mac, dst_ip, src_ip, IP_PROTO_ICMP, reply)

    def handle_udp(self, src_ip: bytes, dst_ip: bytes, body: bytes):
        if len(body) < 8:
            return
        src_port, dst_port, udp_len, _ = struct.unpack("!HHHH", body[:8])
        if udp_len < 8 or udp_len > len(body):
            return
        data = body[8:udp_len]

        if dst_port == 67 and src_port == 68:
            self.handle_dhcp(data)
            return

        if self.local_sntp and dst_ip == self.gateway_ip and dst_port == 53:
            self.handle_local_dns(src_port, data)
            return

        if self.local_sntp and dst_ip == self.gateway_ip and dst_port == 123:
            self.handle_local_ntp(src_port, data)
            return

        # Forward DNS to host resolver if aimed at gateway IP, else direct UDP NAT.
        real_dst_ip = self.upstream_dns if (dst_ip == self.gateway_ip and dst_port == 53) else ip_str(dst_ip)
        key = (src_port, dst_ip, dst_port)
        now = time.monotonic()
        entry = self.udp_flows.get(key)
        if entry is None:
            try:
                sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
                sock.setblocking(False)
                sock.bind(("0.0.0.0", 0))
            except OSError as e:
                self.log(f"UDP socket open failed: {e}")
                return
            self.udp_flows[key] = [sock, now]
            self.sock_to_udp[sock] = key
        else:
            sock = entry[0]
            entry[1] = now
        try:
            sock.sendto(data, (real_dst_ip, dst_port))
            self.log(f"UDP {src_port} -> {ip_str(dst_ip)}:{dst_port} (via {real_dst_ip}) {len(data)}B")
        except OSError as e:
            self.log(f"UDP sendto {real_dst_ip}:{dst_port} failed: {e}")

    def handle_dhcp(self, data: bytes):
        if len(data) < 240 or data[236:240] != DHCP_MAGIC:
            return
        xid = data[4:8]
        flags = struct.unpack("!H", data[10:12])[0]
        chaddr = data[28:44]
        msg_type = None
        i = 240
        while i < len(data):
            opt = data[i]
            if opt == 255:
                break
            if opt == 0:
                i += 1
                continue
            if i + 1 >= len(data):
                break
            olen = data[i + 1]
            if opt == 53 and olen >= 1 and i + 2 < len(data):
                msg_type = data[i + 2]
            i += 2 + olen

        if msg_type == 1:  # DISCOVER -> OFFER
            reply_type = 2
        elif msg_type == 3:  # REQUEST -> ACK
            reply_type = 5
        else:
            return

        self.log(f"DHCP type={msg_type} -> reply={reply_type} yiaddr={ip_str(self.guest_ip)}")
        bootp = bytearray(236)
        bootp[0] = 2  # BOOTREPLY
        bootp[1] = 1  # Ethernet
        bootp[2] = 6  # MAC len
        bootp[4:8] = xid
        struct.pack_into("!H", bootp, 10, flags)
        bootp[16:20] = self.guest_ip  # yiaddr
        bootp[20:24] = self.gateway_ip  # siaddr
        bootp[28:44] = chaddr

        opts = bytearray(DHCP_MAGIC)
        opts += bytes([53, 1, reply_type])
        opts += bytes([54, 4]) + self.gateway_ip
        opts += bytes([51, 4]) + struct.pack("!I", 86400)
        opts += bytes([1, 4]) + ip_bytes("255.255.255.0")
        opts += bytes([3, 4]) + self.gateway_ip
        opts += bytes([6, 4]) + self.gateway_ip
        opts += bytes([255])
        while len(opts) < 64:
            opts.append(0)

        dst_mac = b"\xff\xff\xff\xff\xff\xff" if (flags & 0x8000) else self.guest_mac
        dst_ip = b"\xff\xff\xff\xff" if (flags & 0x8000) else self.guest_ip
        self.send_udp(dst_mac, self.gateway_ip, 67, dst_ip, 68, bytes(bootp) + bytes(opts))

    def handle_local_dns(self, src_port: int, data: bytes):
        if len(data) < 12:
            return
        txid = data[0:2]
        # Walk past QNAME + QTYPE + QCLASS.
        i = 12
        while i < len(data) and data[i] != 0:
            i += 1 + data[i]
        if i + 5 > len(data):
            return
        qend = i + 5
        question = data[12:qend]
        qtype = struct.unpack("!H", data[i + 1 : i + 3])[0]
        if qtype == 1:  # A record -> gateway IP
            header = txid + struct.pack("!HHHHH", 0x8180, 1, 1, 0, 0)
            answer = struct.pack("!HHHIH", 0xC00C, 1, 1, 60, 4) + self.gateway_ip
            resp = header + question + answer
        else:
            header = txid + struct.pack("!HHHHH", 0x8180, 1, 0, 0, 0)
            resp = header + question
        self.log(f"Local DNS reply qtype={qtype} -> {ip_str(self.gateway_ip)}")
        self.send_udp(self.guest_mac, self.gateway_ip, 53, self.guest_ip, src_port, resp)

    def handle_local_ntp(self, src_port: int, data: bytes):
        if len(data) < 48:
            return
        # NTP epoch starts 1900-01-01 (2208988800 seconds before UNIX epoch).
        now = time.time() + 2208988800.0
        secs = int(now) & 0xFFFFFFFF
        frac = int((now - int(now)) * (1 << 32)) & 0xFFFFFFFF
        tx_ts = data[40:48]
        # LI=0, VN=4, Mode=4 (Server), Stratum=1, Poll=4, Precision=-20
        resp = struct.pack(
            "!BBBBII4sII8sIIII",
            0x24,
            1,
            4,
            0xEC,
            0,
            0,
            b"LOCL",
            secs,
            frac,
            tx_ts,
            secs,
            frac,
            secs,
            frac,
        )
        self.log(f"Local NTP reply unix={int(now - 2208988800)}")
        self.send_udp(self.guest_mac, self.gateway_ip, 123, self.guest_ip, src_port, resp)

    def close_tcp(self, flow: TcpFlow):
        self.tcp_flows.pop(flow.key, None)
        self.sock_to_tcp.pop(flow.sock, None)
        try:
            flow.sock.close()
        except OSError:
            pass

    def handle_tcp(self, src_ip: bytes, dst_ip: bytes, body: bytes):
        if len(body) < 20:
            return
        src_port, dst_port, seq, ack, off_res, flags = struct.unpack("!HHLLBB", body[:14])
        hdr_len = (off_res >> 4) * 4
        if hdr_len < 20 or hdr_len > len(body):
            return
        data = body[hdr_len:]
        key = (src_port, dst_ip, dst_port)
        flow = self.tcp_flows.get(key)

        syn = (flags & 0x02) != 0
        ack_f = (flags & 0x10) != 0
        fin = (flags & 0x01) != 0
        rst = (flags & 0x04) != 0

        if rst:
            if flow:
                self.close_tcp(flow)
            return

        if syn and not ack_f:
            if flow:
                self.close_tcp(flow)
            try:
                sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
                sock.setblocking(False)
                err = sock.connect_ex((ip_str(dst_ip), dst_port))
                if err not in (0, errno.EINPROGRESS, errno.EWOULDBLOCK):
                    sock.close()
                    return
            except OSError:
                return
            flow = TcpFlow(key, sock, seq)
            self.tcp_flows[key] = flow
            self.sock_to_tcp[sock] = flow
            if err == 0:
                self.complete_tcp_connect(flow)
            return

        if flow is None:
            return

        flow.last_active = time.monotonic()
        if data:
            if seq == flow.guest_ack:
                try:
                    flow.sock.sendall(data)
                except OSError:
                    self.send_tcp(flow, 0x14)  # RST+ACK
                    self.close_tcp(flow)
                    return
                flow.guest_ack = (flow.guest_ack + len(data)) & 0xFFFFFFFF
            self.send_tcp(flow, 0x10)  # ACK

        if fin:
            flow.guest_ack = (flow.guest_ack + 1) & 0xFFFFFFFF
            if not flow.fin_sent:
                self.send_tcp(flow, 0x11)  # FIN+ACK
                flow.host_seq = (flow.host_seq + 1) & 0xFFFFFFFF
                flow.fin_sent = True
            else:
                self.send_tcp(flow, 0x10)  # ACK
            self.close_tcp(flow)

    def complete_tcp_connect(self, flow: TcpFlow):
        err = flow.sock.getsockopt(socket.SOL_SOCKET, socket.SO_ERROR)
        if err != 0:
            self.send_tcp(flow, 0x14)  # RST+ACK
            self.close_tcp(flow)
            return
        flow.connecting = False
        flow.connected = True
        mss_opt = struct.pack("!BBH", 2, 4, TCP_MSS)
        self.send_tcp(flow, 0x12, options=mss_opt)  # SYN+ACK
        flow.host_seq = (flow.host_seq + 1) & 0xFFFFFFFF

    def expire_idle(self):
        now = time.monotonic()
        stale_udp = [k for k, v in self.udp_flows.items() if now - v[1] > UDP_IDLE_SECONDS]
        for k in stale_udp:
            sock, _ = self.udp_flows.pop(k)
            self.sock_to_udp.pop(sock, None)
            try:
                sock.close()
            except OSError:
                pass
        stale_tcp = [f for f in self.tcp_flows.values() if now - f.last_active > TCP_IDLE_SECONDS]
        for f in stale_tcp:
            self.close_tcp(f)

    def run(self):
        stdin_fd = sys.stdin.fileno()
        os.set_blocking(stdin_fd, False)
        buf = b""
        last_gc = time.monotonic()
        while True:
            rlist = [stdin_fd] + list(self.sock_to_udp.keys()) + [
                f.sock for f in self.tcp_flows.values() if f.connected
            ]
            wlist = [f.sock for f in self.tcp_flows.values() if f.connecting]
            try:
                readable, writable, _ = select.select(rlist, wlist, [], 0.25)
            except (InterruptedError, ValueError):
                continue

            for sock in writable:
                flow = self.sock_to_tcp.get(sock)
                if flow and flow.connecting:
                    self.complete_tcp_connect(flow)

            for item in readable:
                if item == stdin_fd:
                    try:
                        chunk = os.read(stdin_fd, 65536)
                    except BlockingIOError:
                        continue
                    except OSError:
                        return
                    if not chunk:
                        return
                    buf += chunk
                    while b"\n" in buf:
                        raw_line, buf = buf.split(b"\n", 1)
                        line = raw_line.decode("utf-8", errors="ignore")
                        frame = parse_frame_line(line)
                        if frame is not None:
                            self.handle_frame(frame)
                elif item in self.sock_to_udp:
                    key = self.sock_to_udp[item]
                    guest_port, dst_ip, dst_port = key
                    try:
                        data, _ = item.recvfrom(4096)
                    except OSError:
                        continue
                    self.udp_flows[key][1] = time.monotonic()
                    self.log(f"UDP reply {ip_str(dst_ip)}:{dst_port} -> :{guest_port} {len(data)}B")
                    self.send_udp(self.guest_mac, dst_ip, dst_port, self.guest_ip, guest_port, data)
                elif item in self.sock_to_tcp:
                    flow = self.sock_to_tcp[item]
                    try:
                        data = item.recv(TCP_MSS)
                    except OSError:
                        self.send_tcp(flow, 0x14)
                        self.close_tcp(flow)
                        continue
                    flow.last_active = time.monotonic()
                    if not data:
                        if not flow.fin_sent:
                            self.send_tcp(flow, 0x11)
                            flow.host_seq = (flow.host_seq + 1) & 0xFFFFFFFF
                            flow.fin_sent = True
                        self.close_tcp(flow)
                    else:
                        self.send_tcp(flow, 0x18, data=data)  # PSH+ACK
                        flow.host_seq = (flow.host_seq + len(data)) & 0xFFFFFFFF

            now = time.monotonic()
            if now - last_gc > 5.0:
                self.expire_idle()
                last_gc = now


def main():
    parser = argparse.ArgumentParser(description="Userspace NAT/DHCP/DNS bridge for cap-riscv")
    parser.add_argument("--channel", default="ethernet0", help="cap-riscv device channel name")
    parser.add_argument("--guest-ip", default="10.0.2.15", help="IPv4 address assigned to guest")
    parser.add_argument("--gateway-ip", default="10.0.2.2", help="Virtual gateway and DNS IPv4")
    parser.add_argument("--gateway-mac", default="52:54:00:12:34:02", help="Virtual gateway MAC")
    parser.add_argument("--dns", default=None, help="Upstream IPv4 DNS server (default: /etc/resolv.conf)")
    parser.add_argument("--local-sntp", action="store_true", help="Answer DNS/NTP locally from host clock (for offline testing)")
    parser.add_argument("--verbose", action="store_true", help="Log packet forwarding to stderr")
    args = parser.parse_args()

    upstream_dns = args.dns or read_host_dns("1.1.1.1")
    bridge = NetBridge(
        channel=args.channel,
        guest_ip=args.guest_ip,
        gateway_ip=args.gateway_ip,
        gateway_mac=args.gateway_mac,
        upstream_dns=upstream_dns,
        verbose=args.verbose,
        local_sntp=args.local_sntp,
    )
    bridge.run()


if __name__ == "__main__":
    main()
