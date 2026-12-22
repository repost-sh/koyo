//! `koyo mcp` end to end: MCP's JSON-RPC over a pipe, the tools
//! the catalog lists, and a shell driven through them as the client that named itself.

use std::path::Path;

use koyo_term_control::ClientKind;
use koyo_term_control::catalog::Scope;
use koyo_term_mcp::{AppSide, Config, Reach};
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf,
};

use super::{StopOnDrop, connect, test_dir};

/// The client's end of the pipe.
struct Client {
    lines: Lines<BufReader<ReadHalf<DuplexStream>>>,
    writer: WriteHalf<DuplexStream>,
    next: u64,
}

impl Client {
    async fn notify(&mut self, method: &str) {
        let message = json!({ "jsonrpc": "2.0", "method": method });
        self.write(&message).await;
    }

    async fn write(&mut self, message: &Value) {
        let mut line = message.to_string();
        line.push('\n');
        self.writer.write_all(line.as_bytes()).await.unwrap();
    }

    /// Asks `method` and waits for its answer, past any notification.
    async fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.write(&message).await;
        loop {
            let line = self.lines.next_line().await.unwrap().unwrap();
            let answer: Value = serde_json::from_str(&line).unwrap();
            if answer["id"] == id {
                assert!(answer.get("error").is_none(), "{answer}");
                return answer["result"].clone();
            }
        }
    }

    async fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let params = json!({ "name": tool, "arguments": arguments });
        self.ask("tools/call", params).await
    }
}

#[test]
fn an_agent_drives_a_shell_over_mcp() {
    let dir = test_dir("mcp");
    let _stop = StopOnDrop(dir.clone());
    let _daemon = connect(&dir, ClientKind::App);
    let checkout = std::fs::canonicalize(env!("KOYO_CHECKOUT")).unwrap();
    let config = Config {
        daemon: Reach::Own(super::own(&dir)),
        grants: Scope::AGENT.to_vec(),
        cwd: Some(checkout),
        client: None,
        release: "0",
    };
    let home = dir.root().parent().unwrap().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(".zshrc"), "PS1='%# '\n").unwrap();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async move {
        let (ours, theirs) = tokio::io::duplex(1 << 20);
        let connect =
            koyo_term_mcp::on_socket(Err(koyo_app_api::CallError::app_not_running()));
        let app = AppSide {
            connect,
            launcher: None,
            lists: koyo_term_mcp::Lists::Every,
        };
        let server = koyo_term_mcp::Server::new(config, Some(app));
        let server = tokio::spawn(koyo_term_mcp::serve(server, tokio::io::split(theirs)));
        let (reader, writer) = tokio::io::split(ours);
        let mut client = Client {
            lines: BufReader::new(reader).lines(),
            writer,
            next: 0,
        };
        let init = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": { "name": "mcp-test", "version": "0" },
        });
        let welcome = client.ask("initialize", init).await;
        assert_eq!(welcome["capabilities"], json!({ "tools": {} }), "tools are all it has");
        assert_eq!(welcome["serverInfo"]["name"], "koyo");
        assert!(
            welcome["instructions"]
                .as_str()
                .unwrap()
                .contains("person_has_control")
        );
        client.notify("notifications/initialized").await;
        what_it_offers(&mut client).await;

        let open = json!({
            "command": ["/bin/zsh", "-i"],
            "cwd": home,
            "env": { "HOME": home, "ZDOTDIR": home },
        });
        let opened = client.call("terminal_open", open).await;
        assert_eq!(opened["isError"], false, "{opened}");
        let terminal = &opened["structuredContent"]["terminal"];
        assert_eq!(terminal["controller"]["label"], "mcp-test");
        let handle = terminal["terminal"].as_str().unwrap();
        assert!(
            opened["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("opened /bin/zsh -i")
        );
        client
            .call("terminal_wait", json!({ "terminal": handle, "for": "prompt" }))
            .await;

        let echo = json!({
            "terminal": handle,
            "text": "echo from-mcp",
            "enter": true,
            "then": { "wait": { "for": "prompt" }, "read": {} },
        });
        let sent = client.call("terminal_send", echo).await;
        let lines = &sent["structuredContent"]["read"]["lines"];
        assert!(
            lines.as_array().unwrap().contains(&json!("from-mcp")),
            "{sent}"
        );

        let refused = client.call("terminal_read", json!({ "bogus": true })).await;
        assert_eq!(refused["isError"], true);
        assert_eq!(refused["structuredContent"]["code"], "invalid_input");
        assert_eq!(refused["structuredContent"]["retryable"], false);

        assert_eq!(opened["structuredContent"]["terminal"]["chat"], Value::Null);
        stamps_no_chat(&mut client, &home).await;

        drop(client);
        server.await.unwrap().unwrap();
    });
}

/// An agent can't stamp a terminal as a chat: only the app says which chat one runs.
async fn stamps_no_chat(client: &mut Client, home: &Path) {
    let chat = json!({ "provider": "claude", "id": "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11" });
    let stamped = json!({ "cwd": home, "chat": chat });
    let stamped = client.call("terminal_open", stamped).await;
    assert_eq!(stamped["isError"], true, "{stamped}");
    assert_eq!(stamped["structuredContent"]["code"], "invalid_input");
    let listed = client.call("terminal_list", json!({})).await;
    let titles: Vec<&str> = (listed["structuredContent"]["terminals"].as_array().unwrap())
        .iter()
        .filter_map(|terminal| terminal["title"].as_str())
        .collect();
    assert_eq!(titles.len(), 1, "{listed}");
}

/// The catalog's tools with their hints and schemas, and nothing besides.
async fn what_it_offers(client: &mut Client) {
    let tools = client.ask("tools/list", json!({})).await;
    let tools = tools["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(
        names.contains(&"terminal_send") && names.contains(&"terminal_close"),
        "{names:?}"
    );
    let read = tools.iter().find(|t| t["name"] == "terminal_read").unwrap();
    assert_eq!(read["annotations"]["readOnlyHint"], true);
    assert_eq!(read["inputSchema"]["additionalProperties"], false);
}
