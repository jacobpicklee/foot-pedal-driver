//! Read-only probe: finds the FootSwitch's configuration interface and prints its
//! firmware ID, triggers and every slot (pedal) mapping. It only sends *read*
//! commands; it never writes to the pedal's memory.

#[cfg(not(windows))]
fn main() {
    eprintln!("pedal-probe only runs on Windows.");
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
fn run() -> std::io::Result<()> {
    use foot_pedal_driver::pedal::Pedal;
    use foot_pedal_driver::proto::*;

    let mut pedal = Pedal::open()?;
    pedal.verbose = true;
    println!("found: {}", pedal.path);
    println!("opened config interface for read/write: OK");

    println!("\nfirmware id:");
    let firmware = pedal.firmware_id()?;
    println!("firmware id: {firmware:?}");

    println!("\ntriggers:");
    let triggers = pedal.triggers()?;
    println!("triggers (1 = on press, 0 = on release): {triggers:?}");

    // The trigger block always has 15 entries; the real slot count follows the model.
    let slot_count = slot_count(&firmware);
    println!("\nmodel {firmware:?} has {slot_count} slots");
    let mut summary = Vec::new();
    for slot in 1..=slot_count {
        println!("\nslot {slot}:");
        let payload = pedal.read_slot(slot)?;
        if payload.is_empty() {
            println!("slot {slot}: no reply");
            continue;
        }
        let desc = describe_slot(&parse_slot(&payload));
        println!("slot {slot}: {desc}");
        summary.push(format!("{slot:>2}  {}  {desc}", hex(&payload)));
    }

    println!("\nsummary (slot, raw payload, meaning):");
    for line in summary {
        println!("  {line}");
    }
    Ok(())
}
