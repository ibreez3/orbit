use anyhow::{bail, Context, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

pub struct Socks5Bridge {
    local_port: u16,
    shutdown_tx: watch::Sender<bool>,
}

impl Socks5Bridge {
    pub async fn start(socks5_port: u16, target_host: String, target_port: u16) -> Result<Self> {
        if target_host.is_empty() {
            bail!("SOCKS5 target host cannot be empty");
        }
        if target_host.len() > u8::MAX as usize {
            bail!("SOCKS5 target host exceeds 255 bytes");
        }

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("failed to bind local SOCKS5 bridge listener")?;
        let local_port = listener
            .local_addr()
            .context("failed to read local SOCKS5 bridge port")?
            .port();

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((inbound, _)) => {
                                let host = target_host.clone();
                                tokio::spawn(async move {
                                    let _ = handle_connection(inbound, socks5_port, &host, target_port).await;
                                });
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        });

        Ok(Self {
            local_port,
            shutdown_tx,
        })
    }

    pub fn local_port(&self) -> u16 {
        self.local_port
    }
}

impl Drop for Socks5Bridge {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

async fn handle_connection(
    mut inbound: TcpStream,
    socks5_port: u16,
    target_host: &str,
    target_port: u16,
) -> Result<()> {
    let mut upstream = connect_via_socks5(socks5_port, target_host, target_port).await?;
    tokio::io::copy_bidirectional(&mut inbound, &mut upstream)
        .await
        .context("SOCKS5 bridge copy failed")?;
    Ok(())
}

async fn connect_via_socks5(
    socks5_port: u16,
    target_host: &str,
    target_port: u16,
) -> Result<TcpStream> {
    let mut upstream = TcpStream::connect(("127.0.0.1", socks5_port))
        .await
        .context("failed to connect to SOCKS5 proxy")?;

    upstream
        .write_all(&[0x05, 0x01, 0x00])
        .await
        .context("failed to write SOCKS5 greeting")?;

    let mut greeting_reply = [0u8; 2];
    upstream
        .read_exact(&mut greeting_reply)
        .await
        .context("failed to read SOCKS5 greeting reply")?;
    if greeting_reply != [0x05, 0x00] {
        bail!(
            "unexpected SOCKS5 greeting reply: [{:#x}, {:#x}]",
            greeting_reply[0],
            greeting_reply[1]
        );
    }

    let host_bytes = target_host.as_bytes();
    let host_len = u8::try_from(host_bytes.len()).context("target host too long for SOCKS5")?;
    let mut req = Vec::with_capacity(7 + host_bytes.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_len]);
    req.extend_from_slice(host_bytes);
    req.extend_from_slice(&target_port.to_be_bytes());

    upstream
        .write_all(&req)
        .await
        .context("failed to write SOCKS5 CONNECT request")?;

    let mut header = [0u8; 4];
    upstream
        .read_exact(&mut header)
        .await
        .context("failed to read SOCKS5 CONNECT reply header")?;
    if header[0] != 0x05 {
        bail!("unexpected SOCKS5 version in reply: {:#x}", header[0]);
    }
    if header[1] != 0x00 {
        bail!("SOCKS5 CONNECT failed with reply code: {:#x}", header[1]);
    }

    match header[3] {
        0x01 => {
            let mut rest = [0u8; 6];
            upstream
                .read_exact(&mut rest)
                .await
                .context("failed to read SOCKS5 IPv4 bind address")?;
        }
        0x03 => {
            let mut len_buf = [0u8; 1];
            upstream
                .read_exact(&mut len_buf)
                .await
                .context("failed to read SOCKS5 domain length")?;
            let mut rest = vec![0u8; len_buf[0] as usize + 2];
            upstream
                .read_exact(&mut rest)
                .await
                .context("failed to read SOCKS5 domain bind address")?;
        }
        0x04 => {
            let mut rest = [0u8; 18];
            upstream
                .read_exact(&mut rest)
                .await
                .context("failed to read SOCKS5 IPv6 bind address")?;
        }
        other => bail!("unsupported SOCKS5 address type in reply: {:#x}", other),
    }

    Ok(upstream)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn spawn_echo_server() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let (mut reader, mut writer) = socket.split();
                    let _ = tokio::io::copy(&mut reader, &mut writer).await;
                });
            }
        });
        port
    }

    async fn spawn_mock_socks5_server(reply_atyp: u8, expected_host: &'static str, echo_port: u16) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut client, _) = listener.accept().await.unwrap();

            let mut greeting = [0u8; 2];
            client.read_exact(&mut greeting).await.unwrap();
            assert_eq!(greeting[0], 0x05);
            let mut methods = vec![0u8; greeting[1] as usize];
            client.read_exact(&mut methods).await.unwrap();
            assert!(methods.contains(&0x00));
            client.write_all(&[0x05, 0x00]).await.unwrap();

            let mut req_head = [0u8; 5];
            client.read_exact(&mut req_head).await.unwrap();
            assert_eq!(&req_head[..4], &[0x05, 0x01, 0x00, 0x03]);
            let mut host_buf = vec![0u8; req_head[4] as usize];
            client.read_exact(&mut host_buf).await.unwrap();
            let host = String::from_utf8(host_buf).unwrap();
            assert_eq!(host, expected_host);

            let mut port_buf = [0u8; 2];
            client.read_exact(&mut port_buf).await.unwrap();
            let req_port = u16::from_be_bytes(port_buf);
            assert_eq!(req_port, echo_port);

            let mut target = TcpStream::connect(("127.0.0.1", req_port)).await.unwrap();

            let mut reply = vec![0x05, 0x00, 0x00, reply_atyp];
            match reply_atyp {
                0x01 => reply.extend_from_slice(&[127, 0, 0, 1]),
                0x03 => {
                    let domain = b"echo.internal";
                    reply.push(domain.len() as u8);
                    reply.extend_from_slice(domain);
                }
                0x04 => reply.extend_from_slice(&[0u8; 16]),
                _ => unreachable!(),
            }
            reply.extend_from_slice(&req_port.to_be_bytes());
            client.write_all(&reply).await.unwrap();

            let _ = tokio::io::copy_bidirectional(&mut client, &mut target).await;
        });
        port
    }

    #[tokio::test]
    async fn round_trips_payload_through_mock_socks5_all_reply_types() {
        let echo_port = spawn_echo_server().await;
        for atyp in [0x01u8, 0x03u8, 0x04u8] {
            let socks_port = spawn_mock_socks5_server(atyp, "echo.local", echo_port).await;
            let bridge = Socks5Bridge::start(socks_port, "echo.local".to_string(), echo_port)
                .await
                .unwrap();

            let mut client = TcpStream::connect(("127.0.0.1", bridge.local_port()))
                .await
                .unwrap();
            let payload = b"hello-socks5-bridge";
            client.write_all(payload).await.unwrap();

            let mut received = vec![0u8; payload.len()];
            client.read_exact(&mut received).await.unwrap();
            assert_eq!(received, payload);
        }
    }
}
