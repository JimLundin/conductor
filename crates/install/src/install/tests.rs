use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::{Package, Pin, put, sha256};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const DOWNLOAD_PIECES: usize = 128;
const PIECE_BYTES: usize = 65536;
const SEVENS_SHA256: &str =
    "15d3670274ee9cc36af50fee9e6d49164c9eec2228d48fe29e4f313aa3784a91";

async fn serve(listener: TcpListener) -> std::io::Result<()> {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(answer(stream));
            }
            Err(error) => break Err(error),
        }
    }
}

async fn answer(mut stream: TcpStream) -> std::io::Result<()> {
    let mut request = [0u8; 1024];
    let _ = stream.read(&mut request).await?;
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        DOWNLOAD_PIECES.saturating_mul(PIECE_BYTES)
    );
    stream.write_all(head.as_bytes()).await?;
    let piece = std::iter::repeat_n(7u8, PIECE_BYTES).collect::<Vec<u8>>();
    for piece in std::iter::repeat_n(&piece, DOWNLOAD_PIECES) {
        send_throttled(&mut stream, piece).await?;
    }
    stream.shutdown().await
}

async fn send_throttled(
    stream: &mut TcpStream,
    piece: &[u8],
) -> std::io::Result<()> {
    stream.write_all(piece).await?;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    Ok(())
}

fn test_pin(url: &str) -> Pin {
    Pin {
        version: String::from("1.0.0"),
        url: String::from(url),
        sha256: String::from(SEVENS_SHA256),
        package: Package::Binary,
        binary: String::from("tool"),
    }
}

#[tokio::test]
async fn two_installs_at_once_both_end_with_the_verified_binary()
-> Result<(), Box<dyn std::error::Error>> {
    let parent = std::env::temp_dir()
        .join(format!("conductor-install-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&parent);
    std::fs::create_dir_all(parent.join("0.9.0"))?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/tool", listener.local_addr()?);
    tokio::spawn(serve(listener));
    let (first, second) = n0_future::future::zip(
        put("tool", test_pin(&url), &parent),
        put("tool", test_pin(&url), &parent),
    )
    .await;
    let binary = parent.join("1.0.0/tool");
    let left = std::fs::read_dir(&parent)?
        .map(|entry| {
            Ok(entry?
                .file_name()
                .into_string()
                .map_err(|name| format!("{name:?}"))?)
        })
        .collect::<Result<BTreeSet<String>, Box<dyn std::error::Error>>>()?;
    assert_eq!(
        (
            first.map_err(|error| error.to_string()),
            second.map_err(|error| error.to_string())
        ),
        (Ok(binary.clone()), Ok(binary.clone()))
    );
    assert_eq!(
        sha256(&binary).await.map_err(|error| error.to_string()),
        Ok(String::from(SEVENS_SHA256))
    );
    assert_eq!(
        left,
        BTreeSet::from([String::from("1.0.0"), String::from("lock")])
    );
    let _ = std::fs::remove_dir_all(&parent);
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn cancelling_archive_extraction_reaps_before_unlocking()
-> Result<(), Box<dyn std::error::Error>> {
    use std::process::Command;
    use std::time::Duration;

    let parent = root()
        .join("target")
        .join(format!("cancel-install-{}", std::process::id()));
    std::fs::create_dir_all(&parent)?;
    let download = parent.join("1.0.0.download");
    let staging = download.with_extension("unpack");
    let marker = staging.join("pid");
    std::fs::write(&download, b"")?;
    let held = super::lock(&parent).await?;
    let mut extractor = Command::new("sh");
    extractor.args(["-c", "echo $$ > pid; exec sleep 60"]);
    let install = tokio::spawn(super::extract_archive(
        download,
        parent.join("1.0.0"),
        held,
        extractor,
    ));
    let pid = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&marker)
                && let Ok(pid) = text.trim().parse::<u32>()
            {
                break pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    install.abort();
    let _ = install.await;
    let next =
        tokio::time::timeout(Duration::from_secs(5), super::lock(&parent))
            .await??;
    let process = PathBuf::from(format!("/proc/{}", pid?));
    assert!(
        !process.exists(),
        "extractor still exists after lock was acquired"
    );
    super::remove_others(&parent, "1.0.0")?;
    assert!(!staging.exists());
    drop(next);
    std::fs::remove_dir_all(&parent)?;
    Ok(())
}
