use super::owner_name;

#[test]
fn owner_name_reads_the_entry_for_the_uid() {
    let passwd = "#comment:x:5:\nroot:x:0:0\nnobody:x:65534:65534\n";
    assert_eq!(owner_name(passwd, 65534), Some("nobody"));
    assert_eq!(owner_name(passwd, 0), Some("root"));
    assert_eq!(owner_name(passwd, 5), None);
}
