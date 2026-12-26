#![expect(clippy::unwrap_used, reason = "test fixtures")]

use super::{ImageFile, Reader, checked_section};
use crate::error::ImageError;

#[test]
fn section_counts_are_checked_before_allocation() {
    let empty = ImageFile {
        architecture: ncl_objfile::Architecture::Aarch64,
        gc_epoch: 0,
        objects: Vec::new(),
        roots: Vec::new(),
        code: Vec::new(),
        features: Vec::new(),
    };
    let bytes = empty.to_bytes().unwrap();
    assert_eq!(ImageFile::from_bytes(&bytes).unwrap(), empty);
    let mut one_feature = empty;
    one_feature.features.push(String::new());
    assert_eq!(
        ImageFile::from_bytes(&one_feature.to_bytes().unwrap()).unwrap(),
        one_feature
    );
    for offset in [16, 20, 24, 28] {
        for count in [1_u32, u32::MAX] {
            let mut invalid = bytes.clone();
            invalid[offset..offset + 4].copy_from_slice(&count.to_le_bytes());
            assert!(ImageFile::from_bytes(&invalid).is_err());
        }
    }
}

#[test]
fn section_count_and_remaining_payload_are_consistent() {
    let payload = vec![0; 10];
    let reader = Reader::new(&payload);
    assert!(checked_section::<()>(&reader, 2, 5, "test").is_ok());
    assert!(checked_section::<()>(&reader, 3, 5, "test").is_err());
}

#[test]
fn invalid_image_headers_report_the_rejected_field() {
    let image = ImageFile {
        architecture: ncl_objfile::Architecture::Aarch64,
        gc_epoch: 0,
        objects: Vec::new(),
        roots: Vec::new(),
        code: Vec::new(),
        features: Vec::new(),
    };
    let bytes = image.to_bytes().unwrap();
    let mut invalid = bytes.clone();
    invalid[0] ^= 1;
    assert_eq!(ImageFile::from_bytes(&invalid), Err(ImageError::BadMagic));

    let mut invalid = bytes.clone();
    invalid[10] = 255;
    assert_eq!(
        ImageFile::from_bytes(&invalid),
        Err(ImageError::UnknownTag {
            space: "architecture",
            tag: 255,
        })
    );

    for (offset, field) in [
        (11, "pointer width"),
        (12, "endianness"),
        (13, "header size"),
    ] {
        let mut invalid = bytes.clone();
        invalid[offset] = 0;
        assert_eq!(
            ImageFile::from_bytes(&invalid),
            Err(ImageError::InvalidField { field })
        );
    }
}
