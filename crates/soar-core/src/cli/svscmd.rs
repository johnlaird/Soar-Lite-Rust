//! `svs` (Soar 9.6.6 `cli_svs.cpp`; Soar-Rust `svs` feature): turning the spatial visual system
//! on and off, and the inspection tree (`svs S1.scene.sgel …`, `svs filters`, …; kernel::svs::cli).

use super::Agent;

impl Agent {
    pub(crate) fn cmd_svs(&mut self, argv: &[String]) -> Result<String, String> {
        let on = self.k.svs_on();
        let in_sub = self.k.svs.as_ref().map(|s| s.in_sub).unwrap_or(true);
        let in_substate = self.k.svs.as_ref().map(|s| s.states.len() > 1).unwrap_or(false);
        if argv.len() == 1 {
            return Ok(format!("Spatial Visual System is {}", if on { "enabled." } else { "disabled." }));
        }
        if argv.len() == 2 {
            match argv[1].as_str() {
                "--enable" | "-e" | "--on" => {
                    if on {
                        return Ok("Spatial Visual System is already enabled. ".into());
                    }
                    self.k.svs_enable();
                    return Ok("Spatial Visual System enabled. ".into());
                }
                "--disable" | "-d" | "--off" => {
                    if !on {
                        return Ok("Spatial Visual System is already disabled. ".into());
                    }
                    if in_substate {
                        return Err("Cannot disable Spatial Visual System while in a substate. ".into());
                    }
                    // (this leaves ^svs on the top state)
                    self.k.svs.as_mut().unwrap().on = false;
                    return Ok("Spatial Visual System disabled. ".into());
                }
                "--enable-in-substates" => {
                    if in_sub {
                        return Ok("Spatial Visual System is already enabled in substates. ".into());
                    }
                    self.k.svs_enable_in_substates();
                    return Ok("Spatial Visual System enabled in substates. ".into());
                }
                "--disable-in-substates" => {
                    if !in_sub {
                        return Ok("Spatial Visual System is already disabled in substates. ".into());
                    }
                    if in_substate {
                        return Err("Cannot disable Spatial Visual System in substates while in a substate. ".into());
                    }
                    self.k.svs.get_or_insert_with(Default::default).in_sub = false;
                    return Ok("Spatial Visual System disabled in substates. ".into());
                }
                _ => {}
            }
        }
        if !on {
            return Err("Spatial Visual System is currently disabled.  Please enable to execute SVS commands.".into());
        }
        // (the inspection tree: `svs PATH ARGS…`)
        Ok(self.k.svs_cli(argv))
    }
}
