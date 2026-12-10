//! `soar-sml`: a Soar-Lite kernel that SML clients connect to over a socket, as to a Soar
//! 9.6.6 kernel made with `Kernel::CreateKernelInNewThread(port)`: the Soar Java Debugger
//! (`java -jar SoarJavaDebugger.jar -remote -port N`) or Soar's own client libraries
//! (`Kernel::CreateRemoteConnection`).
//!
//! usage: soar-sml [--port N] [--agent NAME [--source FILE]]...   (default port 12121)

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut port = 12121u16;
    let mut i = 0;
    let mut agents: Vec<(String, Vec<String>)> = vec![];
    while i < args.len() {
        match args[i].as_str() {
            "--port" => {
                port = args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or(12121);
                i += 1;
            }
            "--agent" => {
                agents.push((args.get(i + 1).cloned().unwrap_or_default(), vec![]));
                i += 1;
            }
            "--source" => {
                if let Some(a) = agents.last_mut() {
                    a.1.push(args.get(i + 1).cloned().unwrap_or_default());
                }
                i += 1;
            }
            _ => {
                eprintln!("usage: soar-sml [--port N] [--agent NAME [--source FILE]]...");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    let k = match soar_sml::Kernel::listen(port) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("soar-sml: cannot listen on port {}: {}", port, e);
            std::process::exit(1);
        }
    };
    for (name, files) in &agents {
        k.create_agent(name);
        for f in files {
            print!("{}", k.execute(name, &format!("source {{{}}}", f)));
        }
    }
    println!("soar-sml listening on port {}", k.port());
    use std::io::Write;
    let _ = std::io::stdout().flush();
    k.serve();
}
