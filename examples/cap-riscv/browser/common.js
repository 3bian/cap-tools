// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

(function (root) {
  "use strict";

  const LIMIT = 4 * 64 * 1024 + 4096;
  const DELIMITERS = " \t\n\r()[]{},\";";
  const HEX = "0123456789abcdef";

  function narrow(value) {
    return value <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(value) : value;
  }

  function plainSymbol(text) {
    return text !== "true" && text !== "false" && /^[A-Za-z*\/_<>=!?$%&][A-Za-z0-9*\/_<>=!?$%&~^+\-.@#]*$/.test(text);
  }

  function readSymbol(text) {
    return text !== "" && text !== "true" && text !== "false" && !/^([+-]?[0-9.]|#|:)/.test(text);
  }

  function quote(text) {
    let out = '"';
    for (const character of text) {
      const code = character.codePointAt(0);
      if (character === '"') out += '\\"';
      else if (character === "\\") out += "\\\\";
      else if (character === "\n") out += "\\n";
      else if (character === "\t") out += "\\t";
      else if (character === "\r") out += "\\r";
      else if (code < 0x20 || code === 0x7f) out += "\\x" + HEX[code >> 4] + HEX[code & 15] + ";";
      else out += character;
    }
    return out + '"';
  }

  function name(text) {
    return plainSymbol(text) ? text : quote(text);
  }

  function value(field, item) {
    if (typeof item === "boolean") return item ? "true" : "false";
    if (typeof item === "number" || typeof item === "bigint") {
      const big = BigInt(item);
      if (big < 0n || big >= 1n << 64n) throw new RangeError(`field ${field}: ${item} does not fit 64 unsigned bits`);
      return "0x" + big.toString(16);
    }
    if (typeof item === "string") return quote(item);
    if (ArrayBuffer.isView(item) || Array.isArray(item)) {
      return "(byte-array [" + Array.from(item, (byte) => String(byte & 0xff)).join(" ") + "])";
    }
    throw new Error(`field ${field} has a value of no message type`);
  }

  function format(message) {
    const stamp = message.stamp || "next";
    let shown;
    if (stamp === "next") shown = "nil";
    else if (stamp === "at") shown = `(at ${BigInt(message.cycle || 0)})`;
    else if (stamp === "count") shown = String(BigInt(message.cycle || 0));
    else throw new Error(`${stamp} is not a stamp`);
    const fields = message.fields || {};
    const entries = Object.keys(fields)
      .sort()
      .map((field) => `:${field} ${value(field, fields[field])}`);
    return `(msg ${shown} ${name(message.channel)} ${name(message.kind)} {${entries.join(", ")}})`;
  }

  function parse(line) {
    let at = 0;
    const fail = (what) => {
      throw new Error(`${what} at character ${at + 1} of a message`);
    };
    const peek = () => (at < line.length ? line[at] : null);
    const blank = () => {
      while (at < line.length && " \t\r\n,".includes(line[at])) at++;
    };
    const expect = (character) => {
      if (peek() !== character) fail(`\`${character}\` expected`);
      at++;
    };
    const token = () => {
      const start = at;
      while (at < line.length && !DELIMITERS.includes(line[at])) at++;
      return line.slice(start, at);
    };
    const integer = () => {
      const text = token();
      let match = /^0[xX]([0-9a-fA-F]+)$/.exec(text);
      let big;
      if (match) big = BigInt("0x" + match[1]);
      else if ((match = /^2[rR]([01]+)$/.exec(text))) big = BigInt("0b" + match[1]);
      else if ((match = /^8[rR]([0-7]+)$/.exec(text))) big = BigInt("0o" + match[1]);
      else if ((match = /^16[rR]([0-9a-fA-F]+)$/.exec(text))) big = BigInt("0x" + match[1]);
      else if ((match = /^0([0-7]+)$/.exec(text))) big = BigInt("0o" + match[1]);
      else if ((match = /^\+?([0-9]+)$/.exec(text))) big = BigInt(match[1]);
      else fail(`\`${text}\` is not an unsigned integer`);
      if (big >= 1n << 64n) fail(`\`${text}\` does not fit 64 bits`);
      return big;
    };
    const string = () => {
      expect('"');
      let out = "";
      for (;;) {
        const character = peek();
        if (character === null) fail("a string has no closing quote");
        at++;
        if (character === '"') return out;
        if (character !== "\\") {
          out += character;
          continue;
        }
        const escape = peek();
        at++;
        const simple = { a: "\x07", b: "\b", t: "\t", n: "\n", r: "\r", '"': '"', "\\": "\\" }[escape];
        if (simple !== undefined) out += simple;
        else if (escape === "x") {
          const end = line.indexOf(";", at);
          if (end < 0) fail("a \\x escape has no `;`");
          const code = parseInt(line.slice(at, end), 16);
          if (!/^[0-9a-fA-F]+$/.test(line.slice(at, end)) || code > 0x10ffff) fail("a bad \\x escape");
          out += String.fromCodePoint(code);
          at = end + 1;
        } else fail(`\\${escape} is not an escape`);
      }
    };
    const symbolOrString = (what) => {
      if (peek() === '"') return string();
      const text = token();
      if (!readSymbol(text)) fail(`a message's ${what} is a symbol or a string`);
      return text;
    };
    const item = () => {
      if (peek() === '"') return string();
      if (peek() === "(") {
        at++;
        blank();
        if (token() !== "byte-array") fail("a listed value is (byte-array [..])");
        blank();
        expect("[");
        const bytes = [];
        for (;;) {
          blank();
          if (peek() === "]") break;
          const byte = integer();
          if (byte > 255n) fail(`${byte} is not a byte`);
          bytes.push(Number(byte));
        }
        at++;
        blank();
        expect(")");
        return Uint8Array.from(bytes);
      }
      const start = at;
      const text = token();
      if (text === "true" || text === "false") return text === "true";
      at = start;
      return narrow(integer());
    };

    const message = { stamp: "next", channel: "", kind: "", fields: {} };
    blank();
    expect("(");
    blank();
    if (token() !== "msg") fail("a message starts with (msg");
    blank();
    if (peek() === "(") {
      at++;
      blank();
      if (token() !== "at") fail("a listed stamp is (at CYCLE)");
      blank();
      message.stamp = "at";
      message.cycle = narrow(integer());
      blank();
      expect(")");
    } else {
      const start = at;
      if (token() !== "nil") {
        at = start;
        message.stamp = "count";
        message.cycle = narrow(integer());
      }
    }
    blank();
    message.channel = symbolOrString("channel");
    blank();
    message.kind = symbolOrString("kind");
    blank();
    if (peek() === "{") {
      at++;
      for (;;) {
        blank();
        if (peek() === "}") break;
        const key = token();
        if (key.length < 2 || key[0] !== ":" || !/^:[^:]/.test(key)) fail("field names are keywords, like :bytes");
        const field = key.slice(1);
        if (Object.prototype.hasOwnProperty.call(message.fields, field)) fail(`field ${field} is repeated`);
        blank();
        message.fields[field] = item();
      }
      at++;
      blank();
    }
    expect(")");
    blank();
    if (peek() !== null && peek() !== ";") fail("more follows the form");
    return message;
  }

  // Splits bytes or text, however they arrive, into lines, and reads each
  // whole line as a message. Blank lines and `;` comment lines are skipped.
  class Decoder {
    constructor() {
      this.bytes = new Uint8Array(0);
      this.text = new TextDecoder("utf-8", { fatal: true });
    }

    push(chunk) {
      const bytes =
        typeof chunk === "string" ? new TextEncoder().encode(chunk) : chunk instanceof Uint8Array ? chunk : new Uint8Array(chunk);
      const joined = new Uint8Array(this.bytes.length + bytes.length);
      joined.set(this.bytes, 0);
      joined.set(bytes, this.bytes.length);
      const messages = [];
      let start = 0;
      for (let index = 0; index < joined.length; index++) {
        if (joined[index] !== 0x0a) continue;
        const line = this.text.decode(joined.subarray(start, index)).trim();
        start = index + 1;
        if (line === "" || line[0] === ";") continue;
        messages.push(parse(line));
      }
      this.bytes = joined.slice(start);
      if (this.bytes.length > LIMIT) throw new Error(`a line of over ${LIMIT} bytes`);
      return messages;
    }
  }

  function socketAddress(defaultPort, search) {
    const query = new URLSearchParams(search !== undefined ? search : root.location ? root.location.search : "");
    if (query.get("url")) return query.get("url");
    const port = query.get("port") || String(defaultPort);
    const host = (root.location && root.location.hostname) || "127.0.0.1";
    return `ws://${host}:${port}/`;
  }

  function connect(options) {
    const address = options.url || socketAddress(options.port);
    const status = (text, state) => {
      if (options.onStatus) options.onStatus(`${address}: ${text}`, state);
    };
    const link = { socket: null, address, stopped: false };
    const open = () => {
      if (link.stopped) return;
      const socket = new WebSocket(address);
      socket.binaryType = "arraybuffer";
      const decoder = new Decoder();
      let opened = false;
      socket.onopen = () => {
        opened = true;
        link.socket = socket;
        status("connected", "connected");
        if (options.onOpen) options.onOpen();
      };
      socket.onmessage = (event) => {
        let messages;
        try {
          messages = decoder.push(event.data);
        } catch (error) {
          status(`refused the stream: ${error.message}`, "closed");
          socket.close();
          return;
        }
        for (const message of messages) {
          if (options.onMessage) options.onMessage(message);
        }
      };
      socket.onerror = () => {};
      socket.onclose = () => {
        if (link.socket === socket) {
          link.socket = null;
          if (options.onClose) options.onClose();
        }
        status(opened ? "the run ended; waiting for the next" : "waiting for a machine", opened ? "closed" : "waiting");
        if (!link.stopped) setTimeout(open, 1000);
      };
    };
    status("waiting for a machine", "waiting");
    open();
    return {
      address,
      send(message) {
        if (!link.socket || link.socket.readyState !== 1) return false;
        link.socket.send(format({ ...message, stamp: "next" }) + "\n");
        return true;
      },
      close() {
        link.stopped = true;
        if (link.socket) link.socket.close();
      },
    };
  }

  function statusElement(element) {
    return (text, state) => {
      element.textContent = text;
      element.dataset.state = state;
    };
  }

  const CapSim = {
    Decoder,
    connect,
    format,
    parse,
    socketAddress,
    statusElement,
  };
  root.CapSim = CapSim;
  if (typeof module !== "undefined" && module.exports) module.exports = CapSim;
})(typeof globalThis !== "undefined" ? globalThis : this);
