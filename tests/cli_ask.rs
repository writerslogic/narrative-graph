#![cfg(feature = "cli")]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};

const TEXT: &str = "Nora and Elena met Victor by the gate. Elena laughed.\n\n\
“It is late,” said Nora.\n\nThe bell rang twice across the empty yard, and all three of them \
looked up.\n\n“Who rang it?”\n";

fn ask(url: &str, seconds: &str) -> (Vec<Value>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_narrative-graph"))
        .args(["document", "-", "--ask", url, "--ask-seconds", seconds])
        .args(["--ask-trust", "0.999"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(TEXT.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let errors = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{errors}");
    let results = out
        .stdout
        .split(|&b| b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).unwrap())
        .collect();
    (results, errors)
}

#[test]
fn a_model_server_refines_the_second_result() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let answering = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut length = 0;
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if let Some(n) = line.strip_prefix("Content-Length: ") {
                length = n.trim().parse().unwrap();
            }
            if line.trim().is_empty() {
                break;
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        let prompt = body["messages"][0]["content"].as_str().unwrap();
        let victor = prompt
            .lines()
            .find_map(|l| l.strip_suffix(" = Victor"))
            .unwrap();
        let mark = prompt.find("]“Who rang").unwrap();
        let number = prompt[..mark].rsplit('[').next().unwrap();
        let reply =
            json!({"choices": [{"message": {"content": json!({ number: victor }).to_string()}}]});
        write!(stream, "HTTP/1.0 200 OK\r\n\r\n{reply}").unwrap();
        first
    });
    let (results, errors) = ask(&url, "30");
    assert!(answering
        .join()
        .unwrap()
        .starts_with("POST /v1/chat/completions "));
    assert_eq!((results.len(), errors.as_str()), (2, ""));
    let line = &results[1]["dialogue"]["lines"][1];
    assert_eq!(
        (&line["speaker"], &line["supplied"]),
        (&json!("victor"), &json!(true))
    );
    assert_ne!(results[0]["dialogue"]["lines"][1]["supplied"], json!(true));
}

#[test]
fn without_answers_the_second_result_is_the_first_again() {
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = silent.local_addr().unwrap();
    let (results, errors) = ask(&format!("http://{address}"), "1");
    assert_eq!((results.len(), errors.as_str()), (2, ""));
    assert_eq!(results[0], results[1]);

    drop(silent);
    let (results, errors) = ask(&format!("http://{address}"), "5");
    assert_eq!(results[0], results[1]);
    assert!(errors.contains("without the model server"), "{errors}");
}
