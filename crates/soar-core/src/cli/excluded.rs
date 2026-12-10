//! The commands of features Soar-Lite leaves out (episodic memory, reinforcement learning,
//! working-memory activation, chunking and its explainer, SVS). Each shows its settings, which
//! are Soar 9.6.6's defaults with the feature off; anything else warns that the feature is
//! excluded.

use super::Agent;

const EPMEM: &str = "========================================\n        Episodic Memory Settings        \n========================================\nlearning:                            off\n--------------- Encoding ---------------\nphase:                            output\ntrigger:                              dc\nforce:                               off\nexclusions:                  epmem, smem\n--------------- Storage ----------------\ndatabase:                         memory\nappend:                              off\npath:                                   \nlazy-commit:                          on\n-------------- Retrieval ---------------\nbalance:                               1\ngraph-match:                          on\ngraph-match-ordering:          undefined\n------------- Performance --------------\npage-size:                            8k\ncache-size:                        10000\noptimization:                performance\ntimers:                              off\n------------- Experimental -------------\nmerge:                              none\n\n";
const RL: &str = "\nSoar-RL learning: off\ntemporal-extension: on\n\nDiscount\n--------\ndiscount-rate: 0.9\n\nLearning\n--------\nlearning-policy: sarsa\nlearning-rate: 0.3\nhrl-discount: off\nstep-size-parameter: 1\n\nEligibility Traces\n------------------\neligibility-trace-decay-rate: 0\neligibility-trace-tolerance: 0.001\n\nExperimental\n------------\nchunk-stop: on\ndecay-mode: normal\nmeta: off\nmeta-learning-rate: 0.1\nupdate-log-path: \n\napoptosis: none\napoptosis-decay: 0.5\napoptosis-thresh: -2\n\ntrace: off\n\n";
pub(crate) const WMA: &str = "\nWMA activation: off\n\nActivation\n----------\ndecay-rate: -0.5\npetrov-approx: off\n\nForgetting\n----------\ndecay-thresh: -2\nforgetting: off\nforget-wme: all\nfake-forgetting: off\n\nPerformance\n-----------\ntimers: off\nmax-pow-cache: 10\n\n";
const SVS: &str = "Spatial Visual System is disabled.\n";
const EXPLAIN: &str = "=======================================================\n                   Explainer Summary\n=======================================================\nWatch all chunk formations                            No\nExplain justifications                                No\nNumber of specific rules watched                      0\nRules watched:\nNo rule is currently being explained.\nNo chunks have been recorded.\nNo justifications have been recorded.\n-------------------------------------------------------\n\nUse 'explain chunk [ <chunk-name> | id ]' to explore the formation of that chunk.\nUse 'explain ?' to learn more about explain's sub-command and settings.\n";

fn excluded(cmd: &str) -> Result<String, String> {
    Ok(format!("Warning: '{}' is not supported in Soar-Lite (the feature is excluded).\n", cmd))
}

impl Agent {
    pub(crate) fn cmd_excluded(&mut self, cmd: &str, argv: &[String]) -> Result<String, String> {
        // (turning learning off is what Soar-Lite does anyway: Soar's message)
        if argv.len() == 2 {
            match (cmd, argv[1].as_str()) {
                ("learn", "-d" | "--disable" | "--off") => {
                    return Ok("learn is now never\nWarning:  'learn' has been deprecated.  New corresponding command is: chunk never\n".into());
                }
                ("chunk", "never") => return Ok("Learns rules in states: never\n".into()),
                _ => {}
            }
        }
        // (`chunk add-osk`: justifications backtrace through operator selection knowledge)
        if cmd == "chunk" && argv.len() == 3 && argv[1] == "add-osk" && matches!(argv[2].as_str(), "on" | "off") {
            self.k.add_osk = argv[2] == "on";
            return Ok(format!("add-osk is now {}\n", argv[2]));
        }
        if argv.len() > 1 {
            return excluded(cmd);
        }
        match cmd {
            "epmem" => Ok(EPMEM.into()),
            "rl" => Ok(RL.into()),
            "svs" => Ok(SVS.into()),
            // (the explainer and chunking print their screens; the explainer's on a fresh line)
            "explain" => {
                self.fresh_line();
                self.print(EXPLAIN);
                Ok(String::new())
            }
            "chunk" | "learn" => {
                // (justifications are the only rules learned here; each is one substate analyzed)
                let j = self.k.stat_justifications;
                let just = |l: &str, v: String| format!("{}{}{}\n", l, " ".repeat(55usize.saturating_sub(l.len() + v.len())), v);
                let mut o = String::from("=======================================================\n           Explanation-Based Chunking Summary\n=======================================================\nWhen Soar will learn rules                        never\nIncorporate operator selection knowledge            Yes\nInterrupt after learning any rule                    No\nInterrupt after learning from watched rule           No\nInterrupt after learning failure                     No\n\nChunks learned                                        0\n");
                o.push_str(&just("Justifications learned", j.to_string()));
                o.push_str(&just("Substates analyzed", self.k.stat_chunks_attempted.to_string()));
                o.push_str("-------------------------------------------------------\n\nTry 'chunk ?' to learn more about chunking's sub-commands and settings.\nFor a detailed article about the chunk command, use 'help chunk'.\n");
                self.print(&o);
                if cmd == "learn" {
                    return Ok("Warning:  'learn' has been deprecated.  New corresponding command is: chunk\n".into());
                }
                Ok(String::new())
            }
            _ => excluded(cmd),
        }
    }
}
