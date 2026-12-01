//! `ev3s` – EV3 Studio command line.
//!
//! ```text
//! ev3s check  prog.ev3s                 type/syntax check (zh-Hant messages, --lang en)
//! ev3s fmt    prog.ev3s [--write]       canonical formatting
//! ev3s build  prog.ev3s [-o x.rbf]      compile to .rbf
//! ev3s disasm prog.rbf|prog.ev3s        disassemble
//! ev3s run-sim prog.ev3s --until 10 --input "t=1 touch1=1" --png 2.0:out.png
//! ev3s export-ev3 prog.ev3s [-o x.ev3]  EV3-G project (validated)
//! ev3s import-ev3 x.ev3 [-o prog.ev3s]  EV3-G project to text
//! ev3s upload prog.ev3s --project P (--usb | --wifi | --serial PATH | --mock | --sd DIR) [--run]
//! ev3s probes DIR                       EV3-G probe projects (one construct each)
//! ```

mod script;
mod sim;

use clap::{Parser, Subcommand};
use ev3_ir::{Diagnostic, Lang, Program};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "ev3s", version, about = "EV3 Studio command line")]
struct Cli {
    /// Message language: zh (default) or en
    #[arg(long, global = true, default_value = "zh")]
    lang: String,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Check a program for errors
    Check { file: PathBuf },
    /// Print the program in canonical format (or rewrite the file with --write)
    Fmt {
        file: PathBuf,
        #[arg(long)]
        write: bool,
    },
    /// Compile to .rbf
    Build {
        file: PathBuf,
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Write string constants like LEGO's assembler (0x80 instead of LCS 0x84)
        #[arg(long)]
        lms_strings: bool,
    },
    /// Disassemble an .rbf (or compile a .ev3s and disassemble it)
    Disasm { file: PathBuf },
    /// Run in the simulator
    RunSim(sim::SimArgs),
    /// Export an EV3-G project (.ev3)
    ExportEv3 {
        file: PathBuf,
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Project title shown in EV3-G
        #[arg(long)]
        title: Option<String>,
    },
    /// Import an EV3-G project (.ev3 or .ev3p) as text
    ImportEv3 {
        file: PathBuf,
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Upload to the brick (or save into an SD-card folder)
    Upload(UploadArgs),
    /// Write the EV3-G probe projects (one construct per file) into a folder
    Probes { dir: PathBuf },
}

#[derive(clap::Args)]
struct UploadArgs {
    file: PathBuf,
    /// Project folder on the brick (../prjs/<project>/)
    #[arg(long)]
    project: Option<String>,
    /// Program name (default: file name)
    #[arg(long)]
    name: Option<String>,
    #[arg(long)]
    usb: bool,
    /// WiFi: listen for the brick's beacon (or give its IP address)
    #[arg(long)]
    wifi: Option<Option<String>>,
    /// Bluetooth / serial device path (e.g. /dev/tty.EV3-SerialPort, COM5)
    #[arg(long)]
    serial: Option<PathBuf>,
    /// In-process mock brick (for testing)
    #[arg(long)]
    mock: bool,
    /// Save into <DIR>/<project>/<name>.rbf (mounted SD card)
    #[arg(long)]
    sd: Option<PathBuf>,
    /// Start the program after uploading
    #[arg(long)]
    run: bool,
}

fn lang(cli: &Cli) -> Lang {
    Lang::parse(&cli.lang).unwrap_or_default()
}

fn print_diags(d: &[Diagnostic], file: &Path, lang: Lang) {
    for x in d {
        eprintln!("{}: {}", file.display(), x.render(lang));
    }
}

fn read(file: &Path) -> Result<String, String> {
    std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

/// Parses + checks a text program; prints diagnostics.
fn load_program(file: &Path, lang: Lang) -> Result<Program, String> {
    let src = read(file)?;
    let (p, d) = ev3_lang::parse_and_check(&src);
    print_diags(&d, file, lang);
    p.ok_or_else(|| match lang {
        Lang::ZhHant => "程式有錯誤".to_string(),
        Lang::En => "the program has errors".to_string(),
    })
}

fn compile_file(file: &Path, lang: Lang, lms_strings: bool) -> Result<ev3_compiler::Compiled, String> {
    let p = load_program(file, lang)?;
    let opts = ev3_compiler::CompileOptions {
        str_prefix: if lms_strings { ev3_bytecode::StrPrefix::Old } else { ev3_bytecode::StrPrefix::Lcs },
    };
    ev3_compiler::compile(&p, &opts).map_err(|d| {
        print_diags(&d, file, lang);
        "compile failed".to_string()
    })
}

fn is_ext(p: &Path, ext: &str) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case(ext)).unwrap_or(false)
}

/// .rbf bytes from a .rbf or a .ev3s file.
pub fn rbf_of(file: &Path, lang: Lang) -> Result<(Vec<u8>, Option<ev3_compiler::Compiled>), String> {
    if is_ext(file, "rbf") {
        Ok((std::fs::read(file).map_err(|e| e.to_string())?, None))
    } else {
        let c = compile_file(file, lang, false)?;
        Ok((c.bytes.clone(), Some(c)))
    }
}

fn stem(file: &Path) -> String {
    file.file_stem().and_then(|s| s.to_str()).unwrap_or("Program").to_string()
}

fn run(cli: Cli) -> Result<(), String> {
    let lang = lang(&cli);
    match cli.cmd {
        Cmd::Check { file } => {
            let p = load_program(&file, lang)?;
            println!(
                "{}",
                match lang {
                    Lang::ZhHant => format!("OK：{} 個積木，{} 個變數，{} 個自訂積木，{} 個執行緒", p.stmt_count(), p.vars.len(), p.functions.len(), p.threads.len()),
                    Lang::En => format!("OK: {} blocks, {} variables, {} user blocks, {} threads", p.stmt_count(), p.vars.len(), p.functions.len(), p.threads.len()),
                }
            );
            Ok(())
        }
        Cmd::Fmt { file, write } => {
            let src = read(&file)?;
            match ev3_lang::format(&src) {
                Ok(t) => {
                    if write {
                        std::fs::write(&file, t).map_err(|e| e.to_string())?;
                    } else {
                        print!("{t}");
                    }
                    Ok(())
                }
                Err(d) => {
                    print_diags(&d, &file, lang);
                    Err("syntax errors".into())
                }
            }
        }
        Cmd::Build { file, out, lms_strings } => {
            let c = compile_file(&file, lang, lms_strings)?;
            let out = out.unwrap_or_else(|| file.with_extension("rbf"));
            std::fs::write(&out, &c.bytes).map_err(|e| e.to_string())?;
            for w in &c.warnings {
                eprintln!("{}: {}", file.display(), w.render(lang));
            }
            println!("{} ({} bytes, {} objects)", out.display(), c.bytes.len(), c.objects.len());
            Ok(())
        }
        Cmd::Disasm { file } => {
            let (bytes, _) = rbf_of(&file, lang)?;
            print!("{}", ev3_bytecode::disasm::disassemble(&bytes).map_err(|e| e.to_string())?);
            Ok(())
        }
        Cmd::RunSim(args) => sim::run_sim(args, lang),
        Cmd::ExportEv3 { file, out, title } => {
            let p = load_program(&file, lang)?;
            let opts = ev3_ev3g::ExportOptions { project_title: title.unwrap_or_else(|| stem(&file)), ..Default::default() };
            let ex = ev3_ev3g::export_ev3(&p, &opts).map_err(|e| e.to_string())?;
            for w in &ex.warnings {
                eprintln!("warning: {w}");
            }
            let report = ev3_ev3g::validate_ev3(&ex.bytes);
            if !report.problems.is_empty() {
                for pr in &report.problems {
                    eprintln!("validator: {pr}");
                }
                return Err("exported project failed validation".into());
            }
            let out = out.unwrap_or_else(|| file.with_extension("ev3"));
            std::fs::write(&out, &ex.bytes).map_err(|e| e.to_string())?;
            println!("{} ({} blocks, {} bytes, validator OK; not yet opened in real EV3-G)", out.display(), ex.block_count, ex.bytes.len());
            Ok(())
        }
        Cmd::ImportEv3 { file, out } => {
            let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
            let imp = if is_ext(&file, "ev3p") {
                let xml = String::from_utf8_lossy(&bytes).to_string();
                ev3_ev3g::import_ev3p(&xml, &[]).map_err(|e| e.to_string())?
            } else {
                ev3_ev3g::import_ev3(&bytes).map_err(|e| e.to_string())?
            };
            for w in &imp.warnings {
                eprintln!("warning: {w}");
            }
            let text = ev3_lang::print(&imp.program);
            match out {
                Some(o) => std::fs::write(&o, text).map_err(|e| e.to_string())?,
                None => print!("{text}"),
            }
            Ok(())
        }
        Cmd::Upload(a) => upload(a, lang),
        Cmd::Probes { dir } => {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let files = ev3_ev3g::probes::write_probe_set(&dir).map_err(|e| e.to_string())?;
            for f in files {
                println!("{}", f.display());
            }
            Ok(())
        }
    }
}

fn upload(a: UploadArgs, lang: Lang) -> Result<(), String> {
    let (bytes, _) = rbf_of(&a.file, lang)?;
    let name = a.name.clone().unwrap_or_else(|| stem(&a.file));
    let project = a.project.clone().unwrap_or_else(|| name.clone());
    if let Some(dir) = &a.sd {
        let p = ev3_link::save_to_sd_folder(dir, &project, &name, &bytes).map_err(|e| e.to_string())?;
        println!("saved {}", p.display());
        return Ok(());
    }
    if a.mock {
        let mut b = ev3_link::Brick::new(ev3_link::mock::MockTransport::new(ev3_link::mock::MockBrick::new()));
        let path = b.upload_program(&project, &name, &bytes).map_err(|e| e.to_string())?;
        if a.run {
            b.run_program(&path).map_err(|e| e.to_string())?;
        }
        println!("mock brick: uploaded {path}");
        return Ok(());
    }
    let path = link::upload_real(&a, &project, &name, &bytes)?;
    println!("uploaded {path}");
    Ok(())
}

mod link {
    use super::UploadArgs;

    #[allow(unused_variables)]
    pub fn upload_real(a: &UploadArgs, project: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        if let Some(path) = &a.serial {
            let t = ev3_link::SerialTransport::open(path).map_err(|e| e.to_string())?;
            return finish(ev3_link::Brick::new(t), a, project, name, bytes);
        }
        if let Some(ip) = &a.wifi {
            // listen for the brick's UDP beacon (needed for its serial number), then connect
            let found = ev3_link::discover_wifi_bricks(std::time::Duration::from_secs(10)).map_err(|e| e.to_string())?;
            let b = found
                .iter()
                .find(|b| ip.as_ref().map(|want| b.ip.to_string() == *want).unwrap_or(true))
                .ok_or("no EV3 brick found on WiFi (beacon not received within 10 s)")?;
            let t = ev3_link::WifiTransport::connect(b, std::time::Duration::from_secs(10)).map_err(|e| e.to_string())?;
            return finish(ev3_link::Brick::new(t), a, project, name, bytes);
        }
        if a.usb {
            #[cfg(feature = "usb")]
            {
                let t = ev3_link::UsbTransport::open_first().map_err(|e| e.to_string())?;
                return finish(ev3_link::Brick::new(t), a, project, name, bytes);
            }
            #[cfg(not(feature = "usb"))]
            return Err("this ev3s was built without USB support (build with --features usb)".into());
        }
        Err("choose --usb, --wifi, --serial PATH, --mock or --sd DIR".into())
    }

    fn finish<T: ev3_link::Transport>(mut b: ev3_link::Brick<T>, a: &UploadArgs, project: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        let path = b.upload_program(project, name, bytes).map_err(|e| e.to_string())?;
        if a.run {
            b.run_program(&path).map_err(|e| e.to_string())?;
        }
        Ok(path)
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ev3s: {e}");
            ExitCode::FAILURE
        }
    }
}
