//! Writes one slot of the FootSwitch's memory, then reads it back.
//!
//! Usage: `pedal-write <slot> <8 hex bytes>`, e.g.
//!   pedal-write 2 08 01 00 73 00 00 00 00   (F24, hold)
//!   pedal-write 2 08 0A 02 00 00 00 00 00   (restore the bytes ElfKey left)
//!
//! It prints the slot's current bytes before writing so they can always be restored.
//! Only single-report payloads (first byte 0x08) are accepted.
//!
//! `pedal-write triggers <0|1>...` replaces the whole trigger block instead, e.g.
//!   pedal-write triggers 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1   (15 × on-press, as shipped)

#[cfg(not(windows))]
fn main() {
    eprintln!("pedal-write only runs on Windows.");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn run() -> Result<(), Box<dyn std::error::Error>> {
    use foot_pedal_driver::pedal::Pedal;
    use foot_pedal_driver::proto::*;

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("triggers") {
        let wanted: Vec<u8> = args[1..]
            .iter()
            .map(|a| a.parse::<u8>())
            .collect::<Result<_, _>>()?;
        if wanted.is_empty() || wanted.len() > 15 || wanted.iter().any(|&t| t > 1) {
            return Err("usage: pedal-write triggers <1 to 15 values of 0 or 1>".into());
        }
        let mut pedal = Pedal::open()?;
        println!("pedal: {} at {}", pedal.firmware_id()?, pedal.path);
        println!("triggers before: {:?}", pedal.triggers()?);
        pedal.verbose = true;
        let after = pedal.write_triggers(&wanted)?;
        pedal.verbose = false;
        println!("triggers after:  {after:?}");
        return if after == wanted {
            println!("VERIFIED: trigger block now holds the written values");
            Ok(())
        } else {
            Err("read-back does not match what was written".into())
        };
    }
    if args.len() != 9 {
        return Err("usage: pedal-write <slot> <8 hex bytes>".into());
    }
    let slot: u8 = args[0].parse()?;
    let mut payload: Report = [0; 8];
    for (i, b) in args[1..].iter().enumerate() {
        payload[i] = u8::from_str_radix(b.trim_start_matches("0x"), 16)?;
    }
    if payload[0] != 0x08 {
        return Err("payload must be a single report (first byte 08)".into());
    }

    let mut pedal = Pedal::open()?;
    let firmware = pedal.firmware_id()?;
    let count = slot_count(&firmware);
    println!("pedal: {firmware} ({count} slots) at {}", pedal.path);
    if slot == 0 || slot > count {
        return Err(format!("slot must be 1..={count}").into());
    }

    let before = pedal.read_slot(slot)?;
    println!(
        "slot {slot} before: {}  ({})",
        hex(&before),
        describe_slot(&parse_slot(&before))
    );
    println!(
        "writing slot {slot}: {}  ({})",
        hex(&payload),
        describe_slot(&parse_slot(&payload))
    );

    pedal.verbose = true;
    let after = pedal.write_slot(slot, &payload)?;
    pedal.verbose = false;

    println!(
        "slot {slot} after:  {}  ({})",
        hex(&after),
        describe_slot(&parse_slot(&after))
    );
    if after.get(..8) == Some(&payload[..]) {
        println!("VERIFIED: slot {slot} now holds the written bytes");
        Ok(())
    } else {
        Err("read-back does not match what was written".into())
    }
}
