//! `debug` and `visualize`: Soar's kernel-debugging and GraphViz commands. Their help screens
//! are Soar's; `debug time` and `debug port` work; the rest reach Soar kernel internals (memory
//! pools, the symbol table) or GraphViz, which Soar-Lite does not have.

use super::Agent;

const DEBUG_INTRO: &str = "The debug command contains low-level technical debugging commands.\n\nUse 'debug ?' to learn more about the debug command.\n";
const DEBUG_HELP: &str = "======================================================================\n                     Debug Commands and Settings                      \n======================================================================\nallocate [pool blocks]         Allocates extra memory to a memory pool\ninternal-symbols                                   Prints symbol table\nport                                             Prints listening port\ntime <command> [args]           Executes command and prints time spent\n";
const VIZ_INTRO: &str = "Visualize creates graphical representations of Soar's memory systems and past learning events.\n\nUse 'visualize ?' and 'help visualize' to learn more about the visualize command.\n";
const VIZ_HELP: &str = "======= Visualization Commands and Settings =======\nvisualize ?                                           Print this help listing\nvisualize [wm | smem | epmem] [id] [depth]            Visualize contents of memory system\nvisualize [ identity_graph | ebc_analysis]            Visualize EBC explainer analysis\n------------------ Presentation -------------------\nrule-format                          [ name | FULL]   Print all conditions and actions or just the rule name\nmemory-format                      [ node | RECORD]   Print memories as records or just simple nodes\nline-style                                 polyline   GraphViz line style that will be used\nseparate-states                        [ ON | off ]   Create links between different goal states\narchitectural-wmes                     [ on | OFF ]   Include WMEs created by the Soar architecture\ncolor-identities                       [ on | OFF ]   Color identities differently\nuse-joined-identities                  [ ON | off ]   Color using final joined identities\n------------------ File Handling ------------------\nfile-name                                  soar_viz   \nuse-same-file                          [ on | OFF ]   Whether to create new files each time\ngenerate-image                         [ ON | off ]   Whether an image should be created\nimage-type                                      svg   Image type that will be generated\n------------------ Post Actions -------------------\nviewer-launch                          [ ON | off ]   Launch image in viewer\neditor-launch                          [ on | OFF ]   Open data file in editor\nprint-debug                            [ on | OFF ]   Print data file to screen for debugging\n\nTo change a setting:                                  visualize <setting> [<value>]\nFor a detailed explanation of these settings:         help visualize\n";

impl Agent {
    /// `debug`.
    pub(crate) fn cmd_debug(&mut self, argv: &[String]) -> Result<String, String> {
        match argv.get(1).map(|s| s.as_str()) {
            None => Ok(DEBUG_INTRO.into()),
            Some("?") | Some("help") => Ok(format!("{}command failed (see return string for details)\n", DEBUG_HELP)),
            Some("time") => {
                if argv.len() < 3 {
                    return Err("You must submit a command that you'd like timed.".into());
                }
                let t0 = std::time::Instant::now();
                let r = self.execute(&argv[2..].join(" "));
                let dt = t0.elapsed().as_secs_f64();
                Ok(format!("{}\n({}s) real\n", r, dt))
            }
            Some("port") => Ok("0\n".into()),
            Some("allocate") | Some("internal-symbols") => {
                Err("Warning: memory pools and the symbol table are Soar kernel internals, not supported in Soar-Lite.".into())
            }
            Some(x) => Err(format!("Debug| Invalid command: {}.\n\nSyntax: Debug [command]", x)),
        }
    }

    /// `visualize`.
    pub(crate) fn cmd_visualize(&mut self, argv: &[String]) -> Result<String, String> {
        const SUBS: [&str; 20] = [
            "wm", "smem", "epmem", "identity_graph", "ebc_analysis", "rule-format", "memory-format", "line-style", "separate-states",
            "architectural-wmes", "color-identities", "use-joined-identities", "file-name", "use-same-file", "generate-image",
            "image-type", "viewer-launch", "editor-launch", "print-debug", "help",
        ];
        match argv.get(1).map(|s| s.as_str()) {
            None => Ok(VIZ_INTRO.into()),
            Some("?") | Some("help") => Ok(VIZ_HELP.into()),
            Some(x) if SUBS.contains(&x) => Err("Warning: 'visualize' (GraphViz output) is not supported in Soar-Lite.".into()),
            Some(_) => Err("Invalid visualize sub-command.  Use 'soar ?' to see a list of valid sub-commands and settings.".into()),
        }
    }
}
