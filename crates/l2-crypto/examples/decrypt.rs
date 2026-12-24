use std::path::Path;

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        eprintln!("usage: decrypt <input> <output>");
        std::process::exit(2);
    };
    let data = std::fs::read(&input).expect("read");
    let plain = l2_crypto::decrypt(&data, Path::new(&input)).expect("decrypt");
    std::fs::write(&output, plain.as_ref()).expect("write");
    println!("{} bytes", plain.len());
}
