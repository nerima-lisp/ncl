use std::path::{Path, PathBuf};

use crate::{Evaluation, RuntimeError};
use ncl_object::Word;

pub mod graph;

const FASL_FEATURES: u64 = 0;
const PAYLOAD_MAGIC: &[u8] = b"NCLRTFASL";
const PAYLOAD_VERSION: u16 = 2;
pub const FASL_OVERHEAD: usize = 64 + PAYLOAD_MAGIC.len() + 2 + 8 + 8;

pub fn source(runtime: &mut Evaluation<'_>, source: &str) -> Result<Word, RuntimeError> {
    let result = crate::load::source_forms(runtime, source);
    runtime.clear_pending_undefined_function_condition();
    result
}

/// Compile the source file at `path` and return the path of the FASL beside it.
pub fn file(runtime: &mut Evaluation<'_>, path: &Path) -> Result<PathBuf, RuntimeError> {
    let output_path = path.with_extension("fasl");
    file_to(runtime, path, &output_path)?;
    Ok(output_path)
}

/// Compile the source file at `path`, writing the FASL to `output_path`.
pub fn file_to(
    runtime: &mut Evaluation<'_>,
    path: &Path,
    output_path: &Path,
) -> Result<(), RuntimeError> {
    let bytes = crate::load::limited::read_file(path).map_err(|error| RuntimeError::Io {
        path: path.display().to_string(),
        error,
    })?;
    let contents = String::from_utf8(bytes)
        .map_err(|_| RuntimeError::Native("source file is not valid UTF-8".to_owned()))?;
    let mut graph = graph::Capture::new(runtime)?;
    crate::load::source_forms_with_capture(
        runtime,
        &contents,
        crate::evalwhen::TopLevelMode::CompileFile {
            compile_time_too: false,
        },
        &mut graph,
    )?;
    let graph = graph.finish().encode()?;
    let fasl = ncl_objfile::Fasl {
        header: ncl_objfile::FaslHeader {
            architecture: host_architecture(),
            features: FASL_FEATURES,
        },
        sections: ncl_objfile::FaslSection {
            code: Vec::new(),
            relocations: Vec::new(),
            constants: Vec::new(),
            symbols: Vec::new(),
            stack_maps: Vec::new(),
            debug: encode_payload(&graph)?,
        },
    };
    let bytes = ncl_objfile::FaslWriter::write(&fasl)?;
    write_fasl(output_path, &bytes, crate::load::limited::FASL_LIMIT)
}

fn write_fasl(output_path: &Path, bytes: &[u8], limit: usize) -> Result<(), RuntimeError> {
    if bytes.len() > limit {
        return Err(RuntimeError::Native(
            "compiled FASL exceeds load size limit".to_owned(),
        ));
    }
    std::fs::write(output_path, bytes).map_err(|error| RuntimeError::Io {
        path: output_path.display().to_string(),
        error,
    })
}

pub fn is_fasl(bytes: &[u8]) -> bool {
    bytes.get(..8) == Some(b"NCLFASL\0")
}

pub fn decode_payload(bytes: &[u8]) -> Result<graph::Graph, RuntimeError> {
    let header_len = PAYLOAD_MAGIC.len() + 2 + 8 + 8;
    if bytes.len() < header_len || bytes.get(..PAYLOAD_MAGIC.len()) != Some(PAYLOAD_MAGIC) {
        return Err(RuntimeError::Native(
            "invalid runtime FASL payload magic".to_owned(),
        ));
    }
    let version_start = PAYLOAD_MAGIC.len();
    let version = u16::from_le_bytes(
        bytes
            .get(version_start..version_start + 2)
            .ok_or_else(|| RuntimeError::Native("invalid runtime FASL payload version".to_owned()))?
            .try_into()
            .map_err(|_| RuntimeError::Native("invalid runtime FASL payload version".to_owned()))?,
    );
    if version != PAYLOAD_VERSION {
        return Err(RuntimeError::Native(
            "unsupported runtime FASL payload version".to_owned(),
        ));
    }
    let length_start = version_start + 2;
    let source_len = u64::from_le_bytes(
        bytes
            .get(length_start..length_start + 8)
            .ok_or_else(|| RuntimeError::Native("invalid runtime FASL source length".to_owned()))?
            .try_into()
            .map_err(|_| RuntimeError::Native("invalid runtime FASL source length".to_owned()))?,
    );
    let hash_start = length_start + 8;
    let expected_hash = u64::from_le_bytes(
        bytes
            .get(hash_start..hash_start + 8)
            .ok_or_else(|| RuntimeError::Native("invalid runtime FASL source hash".to_owned()))?
            .try_into()
            .map_err(|_| RuntimeError::Native("invalid runtime FASL source hash".to_owned()))?,
    );
    let source_start = header_len;
    let source_end = source_start
        .checked_add(
            usize::try_from(source_len)
                .map_err(|_| RuntimeError::Native("runtime FASL source is too large".to_owned()))?,
        )
        .ok_or_else(|| RuntimeError::Native("runtime FASL source length overflow".to_owned()))?;
    if source_end != bytes.len() {
        return Err(RuntimeError::Native(
            "invalid runtime FASL payload length".to_owned(),
        ));
    }
    let source = bytes
        .get(source_start..source_end)
        .ok_or_else(|| RuntimeError::Native("invalid runtime FASL source range".to_owned()))?;
    if fnv1a(source) != expected_hash {
        return Err(RuntimeError::Native(
            "runtime FASL source hash mismatch".to_owned(),
        ));
    }
    graph::Graph::decode(source)
}

fn encode_payload(source: &[u8]) -> Result<Vec<u8>, RuntimeError> {
    let source_len = u64::try_from(source.len())
        .map_err(|_| RuntimeError::Native("source is too large for runtime FASL".to_owned()))?;
    let mut payload =
        Vec::with_capacity(PAYLOAD_MAGIC.len() + 2 + std::mem::size_of::<u64>() * 2 + source.len());
    payload.extend_from_slice(PAYLOAD_MAGIC);
    payload.extend_from_slice(&PAYLOAD_VERSION.to_le_bytes());
    payload.extend_from_slice(&source_len.to_le_bytes());
    payload.extend_from_slice(&fnv1a(source).to_le_bytes());
    payload.extend_from_slice(source);
    Ok(payload)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

const fn host_architecture() -> ncl_objfile::Architecture {
    if cfg!(target_arch = "x86_64") {
        ncl_objfile::Architecture::X86_64
    } else {
        ncl_objfile::Architecture::Aarch64
    }
}

#[cfg(test)]
mod payload_tests {
    use super::{PAYLOAD_MAGIC, decode_payload, encode_payload, file_to, graph::Graph, write_fasl};
    use crate::{Runtime, RuntimeError};

    #[test]
    fn fasl_write_enforces_the_size_limit_before_touching_output()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = std::env::temp_dir().join(format!(
            "ncl-fasl-write-limit-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir(&directory)?;
        let path = directory.join("output.fasl");
        let oversized = write_fasl(&path, b"abcd", 3);
        assert!(
            matches!(oversized, Err(RuntimeError::Native(message)) if message == "compiled FASL exceeds load size limit")
        );
        assert!(!path.exists());
        write_fasl(&path, b"abc", 3)?;
        assert_eq!(std::fs::read(&path)?, b"abc");
        assert!(write_fasl(&path, b"abcd", 3).is_err());
        assert_eq!(std::fs::read(&path)?, b"abc");
        std::fs::remove_file(path)?;
        std::fs::remove_dir(directory)?;
        Ok(())
    }

    #[test]
    fn altered_fasl_with_recursive_form_reports_stack_exhaustion()
    -> Result<(), Box<dyn std::error::Error>> {
        use super::graph::Node;
        use ncl_object::ObjectError;

        let graph = Graph {
            forms: vec![0],
            nodes: vec![
                Node::Cons(3, 2),
                Node::String("0123456789abcdef".to_owned()),
                Node::Cons(4, 5),
                Node::Symbol {
                    package: Some("COMMON-LISP".to_owned()),
                    name: "PROGN".to_owned(),
                },
                Node::Nil,
                Node::Nil,
            ],
        };
        let mut encoded = graph.encode()?;
        assert_eq!(encoded.get(43), Some(&4));
        let mut fasl = ncl_objfile::Fasl {
            header: ncl_objfile::FaslHeader {
                architecture: super::host_architecture(),
                features: 0,
            },
            sections: ncl_objfile::FaslSection {
                code: vec![],
                relocations: vec![],
                constants: vec![],
                symbols: vec![],
                stack_maps: vec![],
                debug: encode_payload(&encoded)?,
            },
        };
        let path = std::env::temp_dir().join(format!(
            "ncl-recursive-fasl-{}-{}.fasl",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let original = ncl_objfile::FaslWriter::write(&fasl)?;
        assert_eq!(original.get(134), Some(&4));
        std::fs::write(&path, original)?;
        let mut runtime = Runtime::new()?;
        assert_eq!(runtime.load_file(&path)?, ncl_object::Word::NIL);

        *encoded.get_mut(43).ok_or("missing graph reference")? = 0;
        fasl.sections.debug = encode_payload(&encoded)?;
        let changed = ncl_objfile::FaslWriter::write(&fasl)?;
        assert_eq!(changed.get(134), Some(&0));
        std::fs::write(&path, changed)?;
        let result = runtime.load_file(&path);
        std::fs::remove_file(path)?;
        assert!(matches!(
            result,
            Err(RuntimeError::Object(ObjectError::Storage(
                ncl_sys::StorageCondition::ControlStackExhausted
            )))
        ));
        Ok(())
    }

    #[test]
    fn file_to_rejects_cyclic_creation_forms() -> Result<(), Box<dyn std::error::Error>> {
        let directory = std::env::temp_dir().join(format!(
            "ncl-compile-cycle-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir(&directory)?;
        let source = directory.join("source.lisp");
        let output = directory.join("result.fasl");
        std::fs::write(
            &source,
            "(eval-when (:compile-toplevel :load-toplevel :execute)
               (defclass fasl-cycle-item () ())
               (defmethod make-load-form ((item fasl-cycle-item) &optional environment)
                 (declare (ignore environment))
                 (values (list 'quote item) nil)))
             (defparameter *fasl-cycle-item* #.(make-instance 'fasl-cycle-item))",
        )?;
        let mut runtime = Runtime::new()?;
        let result = runtime.with_evaluator_access(|runtime| file_to(runtime, &source, &output));
        assert!(
            matches!(result, Err(RuntimeError::Native(message)) if message == "invalid runtime FASL object graph")
        );
        assert!(!output.exists());
        std::fs::remove_file(source)?;
        std::fs::remove_dir(directory)?;
        Ok(())
    }

    #[test]
    fn file_to_rejects_invalid_utf8_and_unwritable_output() -> Result<(), Box<dyn std::error::Error>>
    {
        let directory = std::env::temp_dir().join(format!(
            "ncl-compile-boundaries-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir(&directory)?;
        let source = directory.join("source.lisp");
        let output = directory.join("missing").join("result.fasl");
        let mut runtime = Runtime::new()?;
        std::fs::write(&source, [0xff])?;
        let invalid = runtime.with_evaluator_access(|runtime| file_to(runtime, &source, &output));
        std::fs::write(&source, "42")?;
        let unwritable =
            runtime.with_evaluator_access(|runtime| file_to(runtime, &source, &output));
        std::fs::remove_file(&source)?;
        std::fs::remove_dir(&directory)?;
        assert!(
            matches!(invalid, Err(RuntimeError::Native(message)) if message == "source file is not valid UTF-8")
        );
        assert!(matches!(unwritable, Err(RuntimeError::Io { .. })));
        Ok(())
    }

    #[test]
    fn rejects_legacy_and_corrupt_payloads() -> Result<(), Box<dyn std::error::Error>> {
        let graph = Graph {
            forms: vec![],
            nodes: vec![],
        };
        let bytes = encode_payload(&graph.encode()?)?;
        assert!(decode_payload(&bytes).is_ok());
        assert!(decode_payload(&[]).is_err());
        let mut bad_magic = bytes.clone();
        *bad_magic.first_mut().ok_or("missing magic")? ^= 1;
        assert!(decode_payload(&bad_magic).is_err());
        let mut bad_length = bytes.clone();
        *bad_length
            .get_mut(PAYLOAD_MAGIC.len() + 2)
            .ok_or("missing length")? ^= 1;
        assert!(decode_payload(&bad_length).is_err());
        let mut overflow_length = bytes.clone();
        let length_start = PAYLOAD_MAGIC.len() + 2;
        overflow_length
            .get_mut(length_start..length_start + 8)
            .ok_or("missing length")?
            .copy_from_slice(&u64::MAX.to_le_bytes());
        let overflow = decode_payload(&overflow_length);
        if usize::BITS == 64 {
            assert!(
                matches!(overflow, Err(RuntimeError::Native(message)) if message == "runtime FASL source length overflow")
            );
        } else {
            assert!(
                matches!(overflow, Err(RuntimeError::Native(message)) if message == "runtime FASL source is too large")
            );
        }
        let mut legacy = bytes.clone();
        legacy
            .get_mut(PAYLOAD_MAGIC.len()..PAYLOAD_MAGIC.len() + 2)
            .ok_or("missing version")?
            .copy_from_slice(&1_u16.to_le_bytes());
        assert!(decode_payload(&legacy).is_err());
        let mut corrupt = bytes;
        let last = corrupt.last_mut().ok_or("empty payload")?;
        *last ^= 1;
        assert!(decode_payload(&corrupt).is_err());
        Ok(())
    }
}
