"""Compatibility entry point for the packaged local dependency parser."""

import importlib.util
import runpy
from pathlib import Path

PARSER = Path(__file__).resolve().parents[3] / "src" / "bin" / "prepare_dependency_syntax.py"
spec = importlib.util.spec_from_file_location("narrative_graph_dependency_syntax", PARSER)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
bounded_syntax = module.bounded_syntax
load_parser = module.load_parser
passages = module.passages
syntax_tokens = module.syntax_tokens

if __name__ == "__main__":
    runpy.run_path(str(PARSER), run_name="__main__")
