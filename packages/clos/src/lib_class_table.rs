#[derive(Clone, Copy)]
struct ClassDefinition {
    name: BuiltinName,
    superclass: Option<BuiltinName>,
    secondary_superclass: Option<BuiltinName>,
    kind: ClassKind,
}

#[derive(Clone, Copy)]
enum ClassKind {
    BuiltIn,
    Standard,
}

impl ClassKind {
    const fn word(self) -> Word {
        match self {
            Self::BuiltIn => Word::fixnum(0),
            Self::Standard => Word::NIL,
        }
    }
}

const fn class(name: &'static str, superclass: Option<&'static str>) -> ClassDefinition {
    ClassDefinition {
        name: BuiltinName::new(name),
        superclass: match superclass {
            Some(name) => Some(BuiltinName::new(name)),
            None => None,
        },
        secondary_superclass: None,
        kind: ClassKind::BuiltIn,
    }
}

const fn class_with_superclasses(
    name: &'static str,
    superclass: &'static str,
    secondary_superclass: &'static str,
) -> ClassDefinition {
    ClassDefinition {
        name: BuiltinName::new(name),
        superclass: Some(BuiltinName::new(superclass)),
        secondary_superclass: Some(BuiltinName::new(secondary_superclass)),
        kind: ClassKind::BuiltIn,
    }
}

const fn standard_class(name: &'static str, superclass: Option<&'static str>) -> ClassDefinition {
    ClassDefinition {
        name: BuiltinName::new(name),
        superclass: match superclass {
            Some(name) => Some(BuiltinName::new(name)),
            None => None,
        },
        secondary_superclass: None,
        kind: ClassKind::Standard,
    }
}

const CLASS_DEFINITIONS: &[ClassDefinition] = &[
    class("T", None),
    standard_class("STANDARD-OBJECT", Some("T")),
    standard_class("CLASS", Some("STANDARD-OBJECT")),
    standard_class("STANDARD-CLASS", Some("CLASS")),
    standard_class("BUILT-IN-CLASS", Some("CLASS")),
    standard_class("STRUCTURE-CLASS", Some("CLASS")),
    class("NUMBER", Some("T")),
    class("REAL", Some("NUMBER")),
    class("RATIONAL", Some("REAL")),
    class("INTEGER", Some("RATIONAL")),
    class("BIGNUM", Some("INTEGER")),
    class("RATIO", Some("RATIONAL")),
    class("FLOAT", Some("REAL")),
    class("SHORT-FLOAT", Some("FLOAT")),
    class("SINGLE-FLOAT", Some("FLOAT")),
    class("DOUBLE-FLOAT", Some("FLOAT")),
    class("LONG-FLOAT", Some("FLOAT")),
    class("COMPLEX", Some("NUMBER")),
    class("SEQUENCE", Some("T")),
    class("LIST", Some("SEQUENCE")),
    class("CONS", Some("LIST")),
    class("SYMBOL", Some("T")),
    class_with_superclasses("NULL", "SYMBOL", "LIST"),
    class("ARRAY", Some("T")),
    class_with_superclasses("VECTOR", "ARRAY", "SEQUENCE"),
    class("BIT-VECTOR", Some("VECTOR")),
    class("SIMPLE-BIT-VECTOR", Some("BIT-VECTOR")),
    class("SIMPLE-ARRAY", Some("ARRAY")),
    class("STRING", Some("VECTOR")),
    class("BASE-STRING", Some("STRING")),
    class("SIMPLE-STRING", Some("STRING")),
    class_with_superclasses("SIMPLE-BASE-STRING", "SIMPLE-STRING", "BASE-STRING"),
    class("SIMPLE-VECTOR", Some("VECTOR")),
    class("FUNCTION", Some("T")),
    class("COMPILED-FUNCTION", Some("FUNCTION")),
    standard_class("GENERIC-FUNCTION", Some("FUNCTION")),
    standard_class("STANDARD-GENERIC-FUNCTION", Some("GENERIC-FUNCTION")),
    standard_class("METHOD", Some("STANDARD-OBJECT")),
    standard_class("STANDARD-METHOD", Some("METHOD")),
    standard_class("METHOD-COMBINATION", Some("STANDARD-OBJECT")),
    class("STRUCTURE-OBJECT", Some("T")),
    standard_class("EQL-SPECIALIZER", Some("STANDARD-OBJECT")),
    class("HASH-TABLE", Some("T")),
    class("STREAM", Some("T")),
    class("BROADCAST-STREAM", Some("STREAM")),
    class("CONCATENATED-STREAM", Some("STREAM")),
    class("ECHO-STREAM", Some("STREAM")),
    class("FILE-STREAM", Some("STREAM")),
    class("STRING-STREAM", Some("STREAM")),
    class("SYNONYM-STREAM", Some("STREAM")),
    class("TWO-WAY-STREAM", Some("STREAM")),
    class("PACKAGE", Some("T")),
    class("PATHNAME", Some("T")),
    class("LOGICAL-PATHNAME", Some("PATHNAME")),
    class("CHARACTER", Some("T")),
    class("RANDOM-STATE", Some("T")),
    class("READTABLE", Some("T")),
    class("RESTART", Some("T")),
];

