import re, sys
TARGETS = {
    "alloc": ("packages/sys/src/code.rs", r"(pub fn alloc_code\([^{]*\{\n)", "    return Err(CodeError::EmptyAllocation);\n"),
    "decode": ("packages/sys/src/code/frames.rs", r"(pub fn decode\([^{]*\{\n)", "    return Err(SafepointMapError::TruncatedHeader);\n"),
    "find": ("packages/sys/src/code/frames.rs", r"(pub fn find_map\([^{]*\{\n)", "    return None;\n"),
}
path, pattern, body = TARGETS[sys.argv[1]]
text, count = re.subn(pattern, lambda m: m.group(1) + body, open(path).read())
assert count == 1, count
open(path, "w").write(text)
