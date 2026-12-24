use clap::Args as ClapArgs;
use killer_world::session::{Session, SessionEvent};
use l2_dat::Chronicle;
use l2_net::game::packets::{NewCharacter, character_create};
use l2_net::game::server_opcode_name;
use l2_net::transport::{GameConnection, authenticate_for};
use std::collections::BTreeMap;
use std::error::Error;
use std::time::{Duration, Instant};

/// Logs in, enters the world and reports how each server packet decoded.
#[derive(ClapArgs)]
pub struct Args {
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    #[arg(long, default_value_t = 2106)]
    port: u16,
    #[arg(long, env = "KILLER_ACCOUNT")]
    account: String,
    #[arg(long, default_value = "interlude")]
    chronicle: String,
    #[arg(long, default_value_t = 0)]
    slot: i32,
    /// Create a human fighter with this name when the account has no characters.
    #[arg(long)]
    create: Option<String>,
    #[arg(long, default_value_t = 20)]
    seconds: u64,
    /// Give up when the server has not sent UserInfo after this many seconds.
    #[arg(long, default_value_t = 60)]
    enter_seconds: u64,
    /// Print every world event as it is decoded.
    #[arg(long)]
    verbose: bool,
}

fn finished(entered: Option<Instant>, started: Instant, seconds: u64, enter_seconds: u64) -> bool {
    let (since, limit) = match entered {
        Some(at) => (at, seconds),
        None => (started, enter_seconds),
    };
    since.elapsed() >= Duration::from_secs(limit)
}

#[derive(Default)]
struct Tally {
    ok: usize,
    unknown: usize,
    malformed: usize,
    bytes: usize,
}

#[derive(Default)]
struct Report {
    tally: BTreeMap<u8, Tally>,
    events: usize,
}

impl Report {
    fn print(&self) {
        println!("\n{} world events decoded\n", self.events);
        println!("{:<6} {:<36} {:>6} {:>8} {:>10} {:>9}", "opcode", "name", "ok", "no reader", "malformed", "bytes");
        for (opcode, t) in &self.tally {
            println!(
                "{:<6} {:<36} {:>6} {:>8} {:>10} {:>9}",
                format!("{opcode:#04x}"),
                server_opcode_name(*opcode).unwrap_or("?"),
                t.ok,
                t.unknown,
                t.malformed,
                t.bytes
            );
        }
    }
}

fn supported_chronicle(name: &str) -> Result<Chronicle, &'static str> {
    match Chronicle::parse(name) {
        Some(Chronicle::HighFive) => Err("watch works with c4 and interlude only"),
        Some(chronicle) => Ok(chronicle),
        None => Err("unknown chronicle"),
    }
}

pub fn run(args: Args) -> Result<(), Box<dyn Error>> {
    let chronicle = supported_chronicle(&args.chronicle)?;
    let mut password = match std::env::var("KILLER_PASSWORD") {
        Ok(p) if !p.is_empty() => p,
        _ => rpassword::prompt_password("password: ")?,
    };
    let timeout = Duration::from_secs(10);
    let auth = authenticate_for(chronicle, &args.host, args.port, &args.account, &password, timeout)?;
    password.clear();
    password.shrink_to_fit();
    println!("login ok: server {} at {}", auth.server.id, auth.server.address());

    let mut game = GameConnection::connect(&auth.server.address(), timeout)?;
    let mut session = Session::new_for(chronicle, args.account.clone(), auth);
    game.send(session.opening())?;

    let mut report = Report::default();
    let result = watch(&args, &mut game, &mut session, &mut report);
    let _ = game.send(session.logout_packet());
    report.print();
    result
}

fn watch(args: &Args, game: &mut GameConnection, session: &mut Session, report: &mut Report) -> Result<(), Box<dyn Error>> {
    let mut entered: Option<Instant> = None;
    let mut created = false;
    let started = Instant::now();
    loop {
        if finished(entered, started, args.seconds, args.enter_seconds) {
            break;
        }
        let Some(body) = game.receive_timeout(Duration::from_millis(500))? else {
            continue;
        };
        let opcode = body.first().copied().unwrap_or(0);
        if args.verbose {
            println!("<- {opcode:#04x} {} ({} bytes)", server_opcode_name(opcode).unwrap_or("?"), body.len());
        }
        let (event, replies, crypt) = session.on_body(&body);
        if let Some(crypt) = crypt {
            game.enable_crypt(crypt);
        }
        for reply in replies {
            if args.verbose {
                println!("-> {:#04x} ({} bytes)", reply.first().copied().unwrap_or(0), reply.len());
            }
            game.send(reply)?;
        }
        let entry = report.tally.entry(opcode).or_default();
        entry.bytes += body.len();
        match event {
            Some(SessionEvent::Characters(characters)) => {
                entry.ok += 1;
                println!("{} character(s) on the account", characters.len());
                for (slot, c) in characters.iter().enumerate() {
                    println!(
                        "  slot {slot}: {} level {} class {} at {} {} {}",
                        c.name, c.level, c.class_id, c.x, c.y, c.z
                    );
                }
                if characters.is_empty() {
                    match (&args.create, created) {
                        (Some(name), false) => {
                            created = true;
                            game.send(character_create(&NewCharacter {
                                name: name.clone(),
                                race: 0,
                                sex: 0,
                                class_id: 0,
                                int_: 21,
                                str_: 40,
                                con: 43,
                                men: 25,
                                dex: 30,
                                wit: 11,
                                hair_style: 0,
                                hair_color: 0,
                                face: 0,
                            }))?;
                        }
                        _ => return Err("the account has no characters; use --create NAME".into()),
                    }
                } else if entered.is_none() {
                    game.send(session.select(args.slot))?;
                }
            }
            Some(SessionEvent::Refused(why)) => return Err(why.into()),
            Some(SessionEvent::Selected { .. }) => {
                entry.ok += 1;
                println!("character selected; entering the world");
            }
            Some(SessionEvent::UserInfo(head)) => {
                entry.ok += 1;
                if entered.is_none() {
                    entered = Some(Instant::now());
                    println!(
                        "in the world: {} (id {}) level {} class {} at {} {} {}; hp {}/{} run speed {}",
                        head.name,
                        head.object_id,
                        head.level,
                        head.class_id,
                        head.x,
                        head.y,
                        head.z,
                        head.hp,
                        head.max_hp,
                        head.run_speed
                    );
                }
            }
            Some(SessionEvent::Unknown { .. }) => entry.unknown += 1,
            Some(SessionEvent::Malformed { .. }) => {
                entry.malformed += 1;
                println!("MALFORMED {opcode:#04x} {} bytes: {:02x?}", body.len(), &body[..body.len().min(96)]);
            }
            Some(SessionEvent::World(event)) => {
                entry.ok += 1;
                report.events += 1;
                if args.verbose {
                    let text = format!("{event:?}");
                    println!("  {}", text.chars().take(260).collect::<String>());
                }
            }
            Some(SessionEvent::CharCreated) => {
                entry.ok += 1;
                println!("character created");
            }
            Some(SessionEvent::CharCreateFailed(reason)) => return Err(format!("creation refused: {reason}").into()),
            Some(_) | None => entry.ok += 1,
        }
    }
    if entered.is_none() {
        return Err(format!("the server sent no UserInfo within {} s", args.enter_seconds).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use l2_net::transport::frame;
    use std::io::Write;
    use std::net::TcpListener;

    fn ago(seconds: u64) -> Instant {
        Instant::now().checked_sub(Duration::from_secs(seconds)).unwrap()
    }

    #[test]
    fn the_watch_refuses_high_five() {
        assert_eq!(supported_chronicle("interlude"), Ok(Chronicle::Interlude));
        assert_eq!(supported_chronicle("c4"), Ok(Chronicle::C4));
        assert!(supported_chronicle("h5").is_err());
    }

    #[test]
    fn the_report_keeps_the_packets_that_came_before_the_connection_closed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.write_all(&frame::encode(&[0xf9, 1, 2])).unwrap();
        });
        let args = Args {
            host: String::new(),
            port: 0,
            account: String::new(),
            chronicle: String::new(),
            slot: 0,
            create: None,
            seconds: 20,
            enter_seconds: 60,
            verbose: false,
        };
        let mut game = GameConnection::connect(&address, Duration::from_secs(2)).unwrap();
        let mut report = Report::default();
        assert!(watch(&args, &mut game, &mut Session::replaying(Chronicle::Interlude), &mut report).is_err());
        assert_eq!(report.tally[&0xf9].bytes, 3);
        server.join().unwrap();
    }

    #[test]
    fn the_watch_ends_when_the_world_was_not_entered_in_time() {
        assert!(finished(None, ago(61), 20, 60));
        assert!(!finished(None, ago(30), 20, 60));
    }

    #[test]
    fn the_watch_time_counts_from_entering_the_world() {
        assert!(!finished(Some(ago(10)), ago(500), 20, 60));
        assert!(finished(Some(ago(21)), ago(500), 20, 60));
    }
}
