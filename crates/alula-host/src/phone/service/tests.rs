use super::*;

#[test]
fn start_errors_say_what_to_do() {
    let of = |kind: ErrorKind| problem(&io::Error::new(kind, "x"));
    assert_eq!(of(ErrorKind::AddrInUse), Problem::PortInUse);
    assert_eq!(of(ErrorKind::PermissionDenied), Problem::PortDenied);
    assert_eq!(of(ErrorKind::InvalidData), Problem::Damaged);
    assert_eq!(of(ErrorKind::OutOfMemory), Problem::Other("x".to_owned()));
}
