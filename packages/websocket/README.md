# `websocket`

RFC 6455 WebSocket client and server protocol on top of `http`, `crypto`, and `std` tasks (`TcpStream`, `TcpListener`, `spawn`; issue #263).

## Usage

Import the official package directly without adding it to `burdin.toml`:

```burdin
use websocket
use websocket.{CloseCode, Message, WsServer, connect}

fn main() {
    let server = WsServer.bind("127.0.0.1:0").unwrap()
    let addr = server.local_addr()

    let handle = spawn(|| {
        let mut ws = server.accept().unwrap()
        if let Result.Ok(Message.Text(msg)) = ws.recv() {
            ws.send_text(format("echo: {}", msg).as_str()).unwrap()
        }
        let _ = ws.recv()
    })

    let mut client = connect(format("ws://{}/ws", addr).as_str()).unwrap()
    client.send_text("hello").unwrap()
    println("{:?}", client.recv().unwrap())
    client.close(CloseCode.Normal, "done").unwrap()
    let _ = handle.join()
}
```

## Features

- **Opening handshake** (`handshake.bd`): `ws://` URL parsing, `Sec-WebSocket-Key` generation, RFC 6455 `Sec-WebSocket-Accept` (SHA-1 + base64), strict HTTP/1.1 101 Switching Protocols validation, and `Sec-WebSocket-Protocol` negotiation.
- **Framing** (`frame.bd`): 7-bit, 16-bit, and 64-bit payload lengths, client masking / server unmasking, reserved-bit and control-frame validation, and `CloseCode` / `CloseFrame` encoding and validation.
- **Connection & tasks** (`conn.bd`): `WebSocket`, `WsServer`, `WsConfig`, `Message` (`Text`, `Binary`, `Ping`, `Pong`, `Close`), fragmented message reassembly, automatic `Ping` -> `Pong` replies, and RFC 6455 close handshake.

## Examples

- `examples/echo_server` — in-process WebSocket echo server and client exchanging text, binary, fragmented text, ping/pong, and close frames.
- `examples/chat_broadcast` — concurrent multi-client server using `spawn` tasks and subprotocol negotiation.
