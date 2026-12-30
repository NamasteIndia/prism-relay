//! Cloudflare WARP as a WireGuard server (Settings › V2Ray › Add Cloudflare WARP): registers this
//! computer as a device, as Cloudflare's own app does, and makes a configuration of the answer.
//!
//! Cloudflare has no public interface for that, and may change or close this one at any time. It is
//! asked only when the user presses the button and has agreed to Cloudflare's terms, and by our own
//! name: never pass for Cloudflare's app to get around a refusal.

use super::Core;
use crate::v2ray;
use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};
use x25519_dalek::{PublicKey, StaticSecret};

const REGISTER: &str = "https://api.cloudflareclient.com/v0a5641/reg";

/// A registered device.
struct Device {
    /// WireGuard's own configuration.
    conf: String,
    /// For ending the registration again.
    #[cfg(test)]
    answer: Value,
}

impl Core {
    /// Uses Cloudflare WARP: the one in the list, or else a newly registered one.
    pub async fn v2ray_warp(&self) -> Result<()> {
        // A second press waits, and then finds the first one's.
        let _one = self.0.v2ray.registering.lock().await;
        let have = self.settings().v2ray.servers;
        match have.iter().find(|s| v2ray::is_warp(&s.address)) {
            Some(s) => {
                self.update_settings(&json!({"v2ray": {"server": s.id}}))?;
            }
            None => {
                let client = super::v2ray::own_client(&self.settings())?;
                self.v2ray_add(&register(&client).await?.conf)?;
            }
        }
        self.update_settings(&json!({"v2ray": {"enabled": true}}))?;
        Ok(())
    }
}

async fn register(client: &reqwest::Client) -> Result<Device> {
    let mut secret = [0; 32];
    getrandom::fill(&mut secret).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
    let secret = StaticSecret::from(secret);
    let public = BASE64.encode(PublicKey::from(&secret).as_bytes());
    tracing::info!("connection: registering a Cloudflare WARP device at api.cloudflareclient.com");
    let r = client
        .post(REGISTER)
        .json(&json!({
            "key": public,
            "key_type": "curve25519",
            "tunnel_type": "wireguard",
            // When the terms were agreed to.
            "tos": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "model": "PC",
            "locale": "en_US",
            "install_id": "",
            "fcm_token": "",
            "serial_number": "",
        }))
        .send()
        .await
        .context("Cloudflare WARP can't be reached")?;
    let status = r.status();
    if status.as_u16() == 429 {
        bail!(
            "Cloudflare takes no more registrations from your connection for now. Try again later."
        );
    }
    if !status.is_success() {
        bail!("Cloudflare refused the registration ({status})");
    }
    let answer: Value = r
        .json()
        .await
        .context("Cloudflare's answer can't be read")?;
    let conf = configuration(&answer, &BASE64.encode(secret.to_bytes()))
        .context("Cloudflare's answer has no WireGuard server")?;
    Ok(Device {
        conf,
        #[cfg(test)]
        answer,
    })
}

fn configuration(answer: &Value, secret: &str) -> Option<String> {
    // Some versions of the interface put it all into `result`.
    let answer = answer.get("result").unwrap_or(answer);
    let config = answer.get("config")?;
    let peer = config.get("peers")?.get(0)?;
    let key = peer.get("public_key")?.as_str()?;
    let endpoint = peer.get("endpoint")?.get("host")?.as_str()?;
    let own = config.get("interface")?.get("addresses")?;
    let own: Vec<&str> = ["v4", "v6"]
        .iter()
        .filter_map(|v| own.get(v)?.as_str())
        .filter(|a| !a.is_empty())
        .collect();
    let mut conf = format!(
        "[Interface]\nPrivateKey = {secret}\nAddress = {}\nDNS = 1.1.1.1, 1.0.0.1\nMTU = 1280\n",
        own.join(", ")
    );
    if let Some(id) = config.get("client_id").and_then(Value::as_str) {
        conf += &format!("Reserved = {id}\n");
    }
    conf += &format!(
        "\n[Peer]\nPublicKey = {key}\nAllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = {endpoint}\n"
    );
    (!own.is_empty()).then_some(conf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registration_becomes_a_server() {
        let key = BASE64.encode([7; 32]);
        let answer = json!({
            "id": "t.x", "token": "secret",
            "config": {
                "client_id": "8BmS",
                "peers": [{"public_key": key, "endpoint": {
                    "v4": "162.159.192.7:0", "v6": "[2606:4700:d0::a29f:c007]:0",
                    "host": "engage.cloudflareclient.com:2408",
                }}],
                "interface": {"addresses": {"v4": "172.16.0.2", "v6": "2606:4700:110::2"}},
            },
        });
        let conf = configuration(&answer, &key).unwrap();
        let links = v2ray::links_in(&conf);
        let s = v2ray::parse(&links[0]).unwrap();
        assert_eq!(s.name, "Cloudflare WARP");
        assert!(v2ray::is_warp(&s.address));
        assert!(links[0].contains("8BmS"));
        assert_eq!(configuration(&json!({"result": answer}), &key), Some(conf));
        assert!(configuration(&json!({"success": false}), &key).is_none());
        for other in ["warp.example:2408", "cloudflareclient.com.example:1"] {
            assert!(!v2ray::is_warp(other));
        }
    }

    /// Registers a device with Cloudflare, sends this computer through it, and ends the
    /// registration. By hand only (ci.yml, "Try Cloudflare WARP"), as each run is a new device.
    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "registers a device with Cloudflare"]
    async fn warp_for_real() {
        use crate::manager::{CoreOptions, V2rayState};
        use std::time::Duration;
        const TRACE: &str = "https://www.cloudflare.com/cdn-cgi/trace";
        let dir = tempfile::tempdir().unwrap();
        let options = CoreOptions {
            data_dir: dir.path().to_path_buf(),
            ipc: false,
            clipboard: false,
        };
        let core = Core::start(options).await.unwrap();
        let client = super::super::v2ray::own_client(&core.settings()).unwrap();
        let device = register(&client).await.unwrap();
        let config = &device.answer["config"];
        println!(
            "endpoint {} warp_enabled {}",
            config["peers"][0]["endpoint"], device.answer["warp_enabled"]
        );

        let tried = async {
            core.v2ray_add(&device.conf)?;
            let mut works = Vec::new();
            for tunnel in [false, true] {
                core.update_settings(&json!({"v2ray": {"enabled": true, "tunnel": tunnel}}))?;
                tokio::time::sleep(Duration::from_secs(3)).await;
                for _ in 0..60 {
                    let s = core.v2ray_status();
                    if s.tunnel == tunnel && s.ping_ms.is_some() {
                        break;
                    }
                    if s.state == V2rayState::NoAnswer {
                        println!("{:?}", s.error);
                        core.v2ray_test().await;
                    }
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                let s = core.v2ray_status();
                println!("tunnel {tunnel}: {s:?}");
                let port = format!("socks5h://127.0.0.1:{}", core.settings().v2ray.port);
                let mut curl = tokio::process::Command::new("curl.exe");
                curl.args(["-sS", "-m", "20", TRACE]);
                if !tunnel {
                    curl.args(["-x", &port]);
                }
                let out = curl.output().await?;
                let said = String::from_utf8_lossy(&out.stdout).into_owned();
                let on = said.lines().any(|l| l == "warp=on" || l == "warp=plus");
                for line in said
                    .lines()
                    .filter(|l| ["loc=", "colo=", "warp="].iter().any(|k| l.starts_with(k)))
                {
                    println!("{line}");
                }
                println!("{}", String::from_utf8_lossy(&out.stderr));
                works.push(on);
            }
            anyhow::Ok(works)
        };
        let tried = tried.await;
        core.update_settings(&json!({"v2ray": {"enabled": false}}))
            .unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        let (id, token) = (&device.answer["id"], &device.answer["token"]);
        let gone = client
            .delete(format!("{REGISTER}/{}", id.as_str().unwrap()))
            .bearer_auth(token.as_str().unwrap())
            .send()
            .await
            .unwrap();
        println!("registration ended: {}", gone.status());
        core.shutdown().await;
        assert_eq!(tried.unwrap(), [true, true]);
        assert!(gone.status().is_success());
    }
}
