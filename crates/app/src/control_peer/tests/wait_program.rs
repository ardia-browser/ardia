fn main() {
    let mut byte = [0u8; 1];
    while let Ok(read) = std::io::Read::read(&mut std::io::stdin(), &mut byte) {
        if read == 0 {
            break;
        }
    }
}
