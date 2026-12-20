//! squint: host CLI for the barcode reader.

mod parse;
mod record;
mod report;
mod serve;
mod site;
mod source;
mod watch;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};

use source::SourceSpec;

#[derive(Parser)]
#[command(name = "squint", version, about = "Vision-based barcode reader")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args, Clone)]
struct SourceArgs {
    /// Camera index, as listed by `squint devices`.
    #[arg(long, default_value_t = 0)]
    device: u32,
    /// Use a still image as the feed instead of a camera.
    #[arg(long, value_name = "IMAGE", conflicts_with = "device")]
    image: Option<PathBuf>,
}

impl SourceArgs {
    fn spec(&self) -> SourceSpec {
        match &self.image {
            Some(path) => SourceSpec::Still(path.clone()),
            None => SourceSpec::Camera(self.device),
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// List cameras.
    Devices,
    /// Grab one full-resolution frame to disk.
    Snap {
        #[command(flatten)]
        source: SourceArgs,
        #[arg(short, long, default_value = "frame.png")]
        output: PathBuf,
    },
    /// Grab a frame, decode it, append a record.
    Scan {
        #[command(flatten)]
        source: SourceArgs,
        /// JSONL log to append to.
        #[arg(long, default_value = "scans.jsonl")]
        out: PathBuf,
        /// Save the frame that was decoded into this directory.
        #[arg(long, value_name = "DIR")]
        save_images: Option<PathBuf>,
    },
    /// Decode stored images (no camera).
    File {
        #[arg(required = true)]
        images: Vec<PathBuf>,
        /// Print hit rates per symbology and per preprocessing pass, and
        /// timing, instead of records. Exits 2 on a wrong value.
        #[arg(long)]
        report: bool,
        /// Directory of expected-symbol files for --report
        /// (default: `expected/` beside each image's directory).
        #[arg(long, value_name = "DIR")]
        expected: Option<PathBuf>,
        /// Also append the records to this JSONL log.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Add each symbol's data elements to scan records, where its text
    /// follows ISO/IEC 15434, GS1 or a data identifier. Reads JSONL logs (or
    /// stdin), writes records to stdout; the logs are not changed.
    Parse {
        logs: Vec<PathBuf>,
        /// Also guess: read a Code 128, Code 39, Code 93 or DataMatrix whose
        /// text starts like a data identifier (`1P…`, `S…`) as that
        /// identifier and its data. Plain part numbers start the same way,
        /// so use this only on labels known to be written so.
        #[arg(long)]
        prefix: bool,
    },
    /// Continuous: emit a record when a new code set is stable in view.
    Watch {
        #[command(flatten)]
        source: SourceArgs,
        /// JSONL log to append to.
        #[arg(long, default_value = "scans.jsonl")]
        out: PathBuf,
        /// Save the frame behind each record into this directory.
        #[arg(long, value_name = "DIR")]
        save_images: Option<PathBuf>,
    },
    /// Web UI: live view with overlays, scan button, log. LAN-only, no auth.
    Serve {
        #[command(flatten)]
        source: SourceArgs,
        #[arg(long, default_value_t = 8080)]
        port: u16,
        /// JSONL log to append to.
        #[arg(long, default_value = "scans.jsonl")]
        out: PathBuf,
        /// Where scanned frames are saved (default: `frames/` beside the log).
        #[arg(long, value_name = "DIR")]
        save_images: Option<PathBuf>,
        /// Also append a record whenever a new code set is stable in view.
        #[arg(long)]
        watch: bool,
    },
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Devices => {
            let devices = source::list_devices()?;
            if devices.is_empty() {
                bail!("no cameras found");
            }
            for d in devices {
                println!("{}\t{}\t{}", d.index, d.name, d.description);
            }
        }
        Command::Snap { source, output } => {
            let hub = source::start(source.spec())?;
            let frame = hub.settled()?;
            frame
                .image
                .save(&output)
                .with_context(|| format!("writing {}", output.display()))?;
            println!(
                "{} {}x{}",
                output.display(),
                frame.image.width(),
                frame.image.height()
            );
        }
        Command::Scan {
            source,
            out,
            save_images,
        } => {
            let hub = source::start(source.spec())?;
            let frame = hub.settled()?;
            let rec = record::scan_frame(&frame.image, save_images.as_deref())?;
            record::append(&out, &rec)?;
            println!("{}", serde_json::to_string(&rec)?);
        }
        Command::File {
            images,
            report,
            expected,
            out,
        } => {
            if report {
                if !report::run(&images, expected.as_deref())? {
                    return Ok(ExitCode::from(2));
                }
            } else {
                for path in &images {
                    let (rec, _) = record::scan_file(path)?;
                    if let Some(out) = &out {
                        record::append(out, &rec)?;
                    }
                    println!("{}", serde_json::to_string(&rec)?);
                }
            }
        }
        Command::Parse { logs, prefix } => parse::run(&logs, prefix)?,
        Command::Watch {
            source,
            out,
            save_images,
        } => {
            let hub = source::start(source.spec())?;
            watch::run(
                &hub,
                Some(&out),
                save_images.as_deref(),
                |rec| match serde_json::to_string(rec) {
                    Ok(line) => println!("{line}"),
                    Err(e) => eprintln!("could not serialize record: {e}"),
                },
            )?;
        }
        Command::Serve {
            source,
            port,
            out,
            save_images,
            watch,
        } => {
            let hub = source::start(source.spec())?;
            let images = save_images.unwrap_or_else(|| record::default_images_dir(&out));
            serve::run(hub, port, out, images, watch)?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}
