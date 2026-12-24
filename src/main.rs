//! Atlas: an offline map for Precursor.
//!
//! The map, search, routes and all drawing live in `atlas-core` (host-tested).
//! This crate registers with GAM, routes messages, saves, and paints.

mod app;
#[cfg(not(target_family = "wasm"))]
mod disk;
#[cfg(not(target_family = "wasm"))]
mod far;
#[cfg(not(target_family = "wasm"))]
mod feet;
mod file;

use num_traits::{FromPrimitive, ToPrimitive};
use precursor_appkit::{app as kit, keys, pump, store};

/// xous-names server name. Any unique string; NOT the GAM app name.
const SERVER_NAME: &str = "_Atlas offline map_";

#[derive(Debug, num_derive::FromPrimitive, num_derive::ToPrimitive)]
pub(crate) enum AppOp {
    Redraw = 0,
    Rawkeys,
    FocusChange,
    BasisChanged,
    /// Blocking scalar from the pump; answered with `pump::ack`.
    Tick,
    /// News from the call to a computer.
    Far,
    /// So many steps were felt.
    Steps,
    Quit,
}

fn main() -> ! {
    log_server::init_wait().unwrap();
    log::set_max_level(log::LevelFilter::Info);
    log::info!("atlas PID is {}", xous::process::id());

    let xns = xous_names::XousNames::new().unwrap();
    let sid = xns.register_name(SERVER_NAME, None).expect("can't register server");

    // GAM app name comes from apps/manifest.json key "atlas".
    let reg = kit::register(
        &xns,
        sid,
        gam::APP_NAME_ATLAS,
        gam::UxType::Framebuffer,
        kit::Opcodes {
            redraw: AppOp::Redraw.to_u32().unwrap(),
            rawkeys: Some(AppOp::Rawkeys.to_u32().unwrap()),
            focus_change: Some(AppOp::FocusChange.to_u32().unwrap()),
            got_input: None,
        },
    );

    let store = store::Store::open(app::DICT);
    store::watch_bases(xous::connect(sid).unwrap(), AppOp::BasisChanged.to_usize().unwrap());

    let mut app = app::App::new(reg.screen, store);
    app.attach_pump(pump::Pump::spawn(xous::connect(sid).unwrap(), AppOp::Tick.to_usize().unwrap(), app::PAUSE_MS));
    app.attach_far(far::Far::new(xous::connect(sid).unwrap(), AppOp::Far.to_usize().unwrap()));
    app.attach_feet(feet::Feet::new(xous::connect(sid).unwrap(), AppOp::Steps.to_usize().unwrap()));
    let mut foreground = true;

    loop {
        let msg = xous::receive_message(sid).unwrap();
        match FromPrimitive::from_usize(msg.body.id()) {
            Some(AppOp::Redraw) => {
                app.invalidate();
                if foreground {
                    app.draw();
                }
            }
            Some(AppOp::Rawkeys) => xous::msg_scalar_unpack!(msg, k1, k2, k3, k4, {
                for key in keys::decode_rawkeys([k1, k2, k3, k4]) {
                    if app.on_key(key) == atlas_core::atlas::Action::Leave {
                        app.save();
                        kit::leave(app.screen());
                    }
                }
                if foreground {
                    app.draw();
                }
            }),
            Some(AppOp::FocusChange) => xous::msg_scalar_unpack!(msg, code, _, _, _, {
                app.invalidate();
                match kit::focus_state(code) {
                    gam::FocusState::Foreground => {
                        foreground = true;
                        app.on_foreground();
                    }
                    gam::FocusState::Background => {
                        foreground = false;
                        app.save();
                    }
                }
            }),
            Some(AppOp::BasisChanged) => {
                app.reload();
                if foreground {
                    app.draw();
                }
            }
            Some(AppOp::Tick) => {
                if app.tick() && foreground {
                    app.draw();
                }
                pump::ack(&msg);
            }
            Some(AppOp::Far) => {
                if app.far_news() && foreground {
                    app.draw();
                }
            }
            Some(AppOp::Steps) => xous::msg_scalar_unpack!(msg, steps, _, _, _, {
                if app.stepped(steps) && foreground {
                    app.draw();
                }
            }),
            Some(AppOp::Quit) => break,
            None => log::warn!("unknown opcode {:?}", msg.body.id()),
        }
    }
    app.save();
    kit::shutdown(&xns, sid)
}
