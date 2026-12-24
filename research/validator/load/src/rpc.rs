// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! JSON-RPC over one connection that stays open. Only for nodes on this machine: any address but 127.0.0.1 is refused.

use {
    crate::tx::Key,
    serde_json::{json, Value},
    std::{
        io::{Read, Write},
        net::TcpStream,
        time::Duration,
    },
};

pub struct Rpc {
    pub address: String,
    stream: Option<TcpStream>,
}

impl Rpc {
    pub fn new(address: &str) -> Self {
        assert!(address.starts_with("127.0.0.1:"), "this program talks to its own machine only");
        Self { address: address.into(), stream: None }
    }

    fn post(&mut self, body: &str) -> std::io::Result<Vec<u8>> {
        let bad = |text: &str| std::io::Error::other(text.to_string());
        if self.stream.is_none() {
            let s = TcpStream::connect_timeout(&self.address.parse().unwrap(), Duration::from_secs(2))?;
            s.set_read_timeout(Some(Duration::from_secs(20)))?;
            s.set_write_timeout(Some(Duration::from_secs(20)))?;
            s.set_nodelay(true)?;
            self.stream = Some(s);
        }
        let s = self.stream.as_mut().unwrap();
        let head = format!("POST / HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", self.address, body.len());
        s.write_all(head.as_bytes())?;
        s.write_all(body.as_bytes())?;
        let (mut all, mut buffer) = (Vec::new(), [0u8; 65536]);
        let (start, length) = loop {
            let n = s.read(&mut buffer)?;
            if n == 0 {
                return Err(bad("closed"));
            }
            all.extend_from_slice(&buffer[..n]);
            if let Some(end) = all.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&all[..end]).to_lowercase();
                let length = head.lines().find_map(|l| l.strip_prefix("content-length:")?.trim().parse::<usize>().ok());
                break (end + 4, length.ok_or_else(|| bad("no length"))?);
            }
        };
        while all.len() < start + length {
            let n = s.read(&mut buffer)?;
            if n == 0 {
                return Err(bad("closed"));
            }
            all.extend_from_slice(&buffer[..n]);
        }
        Ok(all[start..start + length].to_vec())
    }

    fn json(&mut self, body: &str) -> Result<Value, String> {
        match self.post(body) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
            Err(e) => {
                self.stream = None;
                Err(e.to_string())
            }
        }
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let mut answer = self.json(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string())?;
        match answer.get("error") {
            Some(e) => Err(e.to_string()),
            None => Ok(answer["result"].take()),
        }
    }

    /// Sends transactions (base64) without a trial run. How many were taken.
    pub fn send(&mut self, list: &[String]) -> Result<usize, String> {
        let options = json!({"encoding": "base64", "skipPreflight": true, "maxRetries": 2});
        let calls: Vec<Value> = list.iter().enumerate().map(|(i, t)| json!({"jsonrpc": "2.0", "id": i, "method": "sendTransaction", "params": [t, options]})).collect();
        let answer = self.json(&Value::Array(calls).to_string())?;
        Ok(answer.as_array().map_or(0, |a| a.iter().filter(|x| x.get("result").is_some()).count()))
    }

    pub fn blockhash(&mut self, commitment: &str) -> Result<(Key, u64), String> {
        let v = self.call("getLatestBlockhash", json!([{"commitment": commitment}]))?;
        let hash = v["value"]["blockhash"].as_str().ok_or("no hash")?;
        Ok((crate::tx::id(hash), v["context"]["slot"].as_u64().unwrap_or(0)))
    }

    /// For every signature: None (not there), Some(None) went through, Some(Some(error)) failed
    /// for each signature: the slot in which this node has it, and the error, if there is one
    pub fn statuses(&mut self, list: &[String]) -> Result<Vec<Option<(u64, Option<String>)>>, String> {
        let v = self.call("getSignatureStatuses", json!([list]))?;
        let v = v["value"].as_array().ok_or("no list")?;
        Ok(v.iter().map(|x| if x.is_null() { None } else { Some((x["slot"].as_u64().unwrap_or(0), Some(&x["err"]).filter(|e| !e.is_null()).map(|e| e.to_string()))) }).collect())
    }
}
