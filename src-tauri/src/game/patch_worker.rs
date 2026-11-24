use super::{Control, Progress, archive, model::InstalledFile};
use crate::{manifest::ManifestFile, paths};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

const MAX_MESSAGE: usize = 128 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(crate) struct Job {
    pub parts: Vec<PathBuf>,
    pub root: PathBuf,
    pub game: String,
    pub target: Vec<ManifestFile>,
    pub old: Vec<InstalledFile>,
    pub stage: PathBuf,
}

#[derive(Serialize, Deserialize)]
enum Event {
    Progress(u64, u64),
    Done(archive::PreparedPatch),
    WrongBase,
    Failed(String),
}

pub fn run() -> Result<()> {
    let mut request = Vec::new();
    let read = std::io::stdin().lock().take_line(&mut request)?;
    ensure!(read > 0, "Missing patch worker job");
    let job: Job = serde_json::from_slice(&request)?;
    super::verify::validate_files(&job.target)?;
    let name = job
        .stage
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("stage-"))
        .context("Invalid patch staging folder")?;
    ensure!(
        name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid patch staging folder"
    );
    ensure!(
        job.stage == paths::within(&job.root, &format!(".csore_download_tmp/stage-{name}"))?,
        "Invalid patch staging folder"
    );
    ensure!(
        job.stage.is_dir() && job.stage.read_dir()?.next().is_none(),
        "Patch staging folder is not empty"
    );
    let control = Arc::new(Control::default());
    let watcher = control.clone();
    std::thread::spawn(move || {
        let mut byte = [0];
        let _ = std::io::Read::read(&mut std::io::stdin(), &mut byte);
        watcher.pause();
    });
    let progress: Progress = Arc::new(|_, done, total| {
        let _ = send(Event::Progress(done, total));
    });
    let result = archive::prepare_patch(
        &job.parts,
        &job.root,
        &job.game,
        &job.target,
        &job.old,
        &control,
        &progress,
        &job.stage,
    );
    send(match result {
        Ok(prepared) => Event::Done(prepared),
        Err(error) if error.is::<archive::WrongBase>() => Event::WrongBase,
        Err(error) => Event::Failed(format!("{error:#}")),
    })
}

fn send(event: Event) -> Result<()> {
    let mut output = std::io::stdout().lock();
    serde_json::to_writer(&mut output, &event)?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(())
}

trait BoundedLine: BufRead {
    fn take_line(&mut self, buffer: &mut Vec<u8>) -> Result<usize> {
        let len = std::io::Read::take(self, (MAX_MESSAGE + 1) as u64).read_until(b'\n', buffer)?;
        ensure!(
            len <= MAX_MESSAGE && buffer.last() == Some(&b'\n'),
            "Invalid patch worker message"
        );
        Ok(len)
    }
}
impl<T: BufRead> BoundedLine for T {}

pub(crate) async fn prepare(
    executable: &Path,
    job: &Job,
    control: &Control,
    progress: &Progress,
) -> Result<archive::PreparedPatch> {
    let mut message = serde_json::to_vec(job)?;
    ensure!(message.len() < MAX_MESSAGE, "Patch worker job is too large");
    message.push(b'\n');
    let mut command = tokio::process::Command::new(executable);
    command
        .arg("--patch-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command
        .spawn()
        .context("Could not start the patch worker")?;
    let mut input = child
        .stdin
        .take()
        .context("Patch worker input is unavailable")?;
    let mut output = tokio::io::BufReader::new(
        child
            .stdout
            .take()
            .context("Patch worker output is unavailable")?,
    );
    let result = tokio::select! {
        _ = control.cancelled() => Err(super::Paused.into()),
        result = async {
            input.write_all(&message).await?;
            let mut line = Vec::new();
            loop {
                line.clear();
                let size = tokio::io::AsyncReadExt::take(&mut output, (MAX_MESSAGE+1) as u64)
                    .read_until(b'\n', &mut line).await?;
                ensure!(size > 0 && size <= MAX_MESSAGE, "The patch worker stopped before finishing");
                match serde_json::from_slice::<Event>(&line)? {
                    Event::Progress(done, total) => progress("applying_patch", done, total),
                    Event::Done(prepared) => break Ok(prepared),
                    Event::WrongBase => break Err(archive::WrongBase.into()),
                    Event::Failed(error) => break Err(anyhow::anyhow!(error)),
                }
            }
        } => result,
    };
    drop(input);
    if result.is_err() {
        let _ = child.start_kill();
    }
    let status = child.wait().await?;
    if result.is_ok() {
        ensure!(status.success(), "The patch worker exited unexpectedly");
    }
    result
}
