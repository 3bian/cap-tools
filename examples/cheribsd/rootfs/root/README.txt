Welcome to CheriBSD RV64Y Pure-Capability Kernel (cap-tools)!

Available commands in interactive mode (--cmdline "cap.shell=1"):
  ls [path]         - list files in CPIO rootfs / RAM overlay
  cat <path>        - print file contents (try: cat /etc/motd)
  stat <path>       - show file size, mode, and RV64Y capability bounds
  elfinfo <path>    - inspect ELF64 binary (try: elfinfo /bin/busybox)
  write <p> <text>  - create/update a file in RAM overlay
  rm <path>         - remove a RAM overlay file
  uname             - print CheriBSD RV64Y kernel version
  capinfo           - print active RV64Y capability bounds
  ifconfig          - show vtnet0 MAC, IPv4, netmask, gateway, DNS
  ping <ip>         - send ICMP echo requests over VirtIO-net
  nslookup <host>   - resolve IPv4 A record via DNS over VirtIO-net
  wget <ip> <port> <path> - HTTP GET over TCP/VirtIO-net
  poweroff          - cleanly shut down via SBI SRST
