//! Screen mirroring: the PC runs adb + scrcpy against the phone that asked.

use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};
use tiny_http::Request;

use crate::{fail, ok_json, read_json, Reply};

fn port(v: &Value) -> Option<u16> {
    v.as_str()?.trim().parse().ok().filter(|p| *p > 0)
}

fn adb(args: &[&str]) -> Result<String, Reply> {
    let out = Command::new("adb")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| {
            fail(
                500,
                "adb not found on PC - install scrcpy and add its folder to PATH",
            )
        })?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    Ok(format!("{stdout}{stderr}"))
}

pub fn start(req: &mut Request) -> Reply {
    let Some(ip) = req.remote_addr().map(|a| a.ip().to_string()) else {
        return fail(400, "no address");
    };
    let Some(body) = read_json(req) else {
        return fail(400, "bad request");
    };
    let Some(connect_port) = port(&body["port"]) else {
        return fail(400, "enter the Wireless debugging port");
    };
    let serial = format!("{ip}:{connect_port}");

    // first time only: Android 11+ wants a pairing code
    let code = body["code"].as_str().unwrap_or("").trim();
    if !code.is_empty() {
        let Some(pair_port) = port(&body["pairPort"]) else {
            return fail(400, "enter the pairing port");
        };
        if !code.chars().all(|c| c.is_ascii_digit()) {
            return fail(400, "pairing code must be digits");
        }
        match adb(&["pair", &format!("{ip}:{pair_port}"), code]) {
            Ok(o) if o.contains("Successfully paired") => {}
            Ok(o) => return fail(500, o.trim()),
            Err(r) => return r,
        }
    }
    match adb(&["connect", &serial]) {
        Ok(o) if o.contains("connected to") => {}
        Ok(o) => return fail(500, o.trim()),
        Err(r) => return r,
    }
    match Command::new("scrcpy")
        .args(["-s", &serial, "--window-title", "LanLink mirror"])
        .stdin(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::sleep(Duration::from_millis(250));
            if let Ok(Some(status)) = child.try_wait() {
                return fail(
                    500,
                    &format!("scrcpy exited immediately ({status}) - check the PC console"),
                );
            }
            let _ = std::thread::spawn(move || child.wait());
            ok_json(json!({ "ok": true, "serial": serial }))
        }
        Err(_) => fail(
            500,
            "scrcpy not found on PC - install it and add it to PATH",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::port;
    use serde_json::json;

    #[test]
    fn ports_are_validated() {
        assert_eq!(port(&json!("37123")), Some(37123));
        assert_eq!(port(&json!(" 37123 ")), Some(37123));
        assert_eq!(port(&json!("0")), None);
        assert_eq!(port(&json!("not a port")), None);
        assert_eq!(port(&json!(37123)), None);
    }
}
