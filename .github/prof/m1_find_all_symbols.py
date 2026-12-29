import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import ansi_test_inclusion as inclusion

if sys.argv[1] == "baseline":
    inclusion._in_shard = lambda name, _index, _count: name == "FIND-ALL-SYMBOLS.1"
raise SystemExit(inclusion.main())
