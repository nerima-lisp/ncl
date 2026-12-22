"""Apply one experimental variant to a source checkout: patch.py <src> <variant>."""
import sys
root, variant = sys.argv[1:3]
L = 'packages/compiler/front/src/lower/'

def edit(path, reps):
    p = f'{root}/{path}'
    s = open(p).read()
    for a, b in reps:
        assert s.count(a) == 1, (path, s.count(a), a)
        s = s.replace(a, b)
    open(p, 'w').write(s)

COLLECT = """        let assigned = capture::analyze(body).assigned_names();
        let live = assigned
            .iter()
            .filter_map(|name| match f.env().lookup_variable(name) {
                Some(Slot::Cell(value)) => Some((name, value)),
                Some(Slot::Value(_)) | None => None,
            })
            .collect::<Vec<_>>();
"""

def block_fix():
    enter = """        let token = Self::fresh_token(f)?;
        let start = self.enter(f, region_id)?;
"""
    edit(L + 'control_regions.rs', [
        (COLLECT, ''),
        (enter, enter.replace('        let start', COLLECT + '        let start')),
    ])

def region_fix():
    edit(L + 'capture.rs', [
        ('    lambda_depth: usize,\n}', '    lambda_depth: usize,\n    region_depth: usize,\n    region_assigned: BTreeSet<SymbolRef>,\n}'),
        ('self.assigned.contains(name) && (self.captured.contains(name) || self.lambda_escape)',
         'self.region_assigned.contains(name)\n            || self.assigned.contains(name)\n                && (self.captured.contains(name) || self.lambda_escape)'),
        ('                analysis.assigned.insert(name.clone());\n',
         '                analysis.assigned.insert(name.clone());\n                if analysis.region_depth > 0 {\n                    analysis.region_assigned.insert(name.clone());\n                }\n'),
        ("""            scan(tag, bound, analysis);
            for form in body {
                scan(form, bound, analysis);
            }
""", """            scan(tag, bound, analysis);
            analysis.region_depth += 1;
            for form in body {
                scan(form, bound, analysis);
            }
            analysis.region_depth -= 1;
"""),
        ("""            scan(protected, bound, analysis);
            for form in cleanup {
                scan(form, bound, analysis);
            }
""", """            analysis.region_depth += 1;
            scan(protected, bound, analysis);
            for form in cleanup {
                scan(form, bound, analysis);
            }
            analysis.region_depth -= 1;
"""),
    ])
    edit(L + 'control_regions.rs', [
        ("    pub(super) fn lower_escaping_block(\n", """    pub(super) fn assigned_cells(
        f: &mut FunctionLowerer,
        forms: &[Expr],
    ) -> Vec<(crate::symbols::SymbolRef, ValueId)> {
        capture::analyze(forms)
            .assigned_names()
            .into_iter()
            .filter_map(|name| match f.env().lookup_variable(&name) {
                Some(Slot::Cell(cell)) => Some((name, cell)),
                Some(Slot::Value(_)) | None => None,
            })
            .collect()
    }

    pub(super) fn restore_cells(
        f: &mut FunctionLowerer,
        cells: &[(crate::symbols::SymbolRef, ValueId)],
    ) {
        for (name, cell) in cells {
            f.env().rebind_variable(name, Slot::Cell(*cell));
        }
    }

    pub(super) fn lower_escaping_block(
"""),
        ("""        let first_new_region = self.regions.len();
        let start = self.enter(f, region_id)?;
        let first_new_block = self.blocks.len();
        let value = self.lower_body(f, body)?;
""", """        let first_new_region = self.regions.len();
        let cells = Self::assigned_cells(f, body);
        let start = self.enter(f, region_id)?;
        let first_new_block = self.blocks.len();
        let value = self.lower_body(f, body)?;
"""),
        ("""            binding_targets: Vec::new(),
            depth: 0,
            parent: None,
        });
        f.position(exit)?;
""", """            binding_targets: Vec::new(),
            depth: 0,
            parent: None,
        });
        f.position(exit)?;
        Self::restore_cells(f, &cells);
"""),
    ])
    p = f'{root}/{L}unwind_protect.rs'
    s = open(p).read()
    i = s.index('        // Cleanup runs from both'); j = s.index('        let result = f.fresh_value();')
    s = s[:i] + """        let mut forms = vec![protected_form.clone()];
        forms.extend_from_slice(cleanup);
        let cells = Self::assigned_cells(f, &forms);

""" + s[j:]
    s = s.replace('use super::super::capture;\nuse super::super::env::Slot;\n', '')
    for a, b in [
        ('        let cleanup_block = self.block(f, Vec::new());\n', '        Self::restore_cells(f, &cells);\n        let cleanup_block = self.block(f, Vec::new());\n'),
        ('        if let Some(merge) = merge {\n            f.position(merge)?;\n        }\n', '        Self::restore_cells(f, &cells);\n        if let Some(merge) = merge {\n            f.position(merge)?;\n        }\n'),
    ]:
        assert s.count(a) == 1, a
        s = s.replace(a, b)
    open(p, 'w').write(s)

def verifier():
    edit('packages/ir/src/verify.rs', [("    let mut regions = HashMap::new();\n    for region in &function.handler_regions {\n", """    for block in &function.blocks {
        for (index, op) in block.ops.iter().enumerate() {
            let OpKind::EnterHandler { region } = op.kind else {
                continue;
            };
            if entry.is_none_or(|entry| !dominators.dominates(entry, block.id)) {
                continue;
            }
            for entered in function.handler_regions.iter().filter(|r| r.id == region) {
                for value in entered.binding_targets.iter().chain(&entered.catch_tag) {
                    use_value(
                        *value,
                        block.id,
                        index + block.params.len() + 1,
                        &definitions,
                        &dominators,
                        &mut errors,
                    );
                }
            }
        }
    }
    let mut regions = HashMap::new();
    for region in &function.handler_regions {
""")])

def regalloc():
    edit('packages/codegen/src/regalloc.rs', [("""        &enter_positions,
    );

    let mut intervals""", """        &enter_positions,
    );
    let mut home = HashMap::new();
    for (index, _) in function.params.iter().enumerate() {
        if let (Ok(value), Some(entry)) = (u32::try_from(index), function.blocks.first()) {
            home.insert(ValueId(value), entry.id);
        }
    }
    for block in &function.blocks {
        for param in &block.params {
            home.insert(param.value, block.id);
        }
        for op in &block.ops {
            for (value, _) in &op.results {
                home.insert(*value, block.id);
            }
        }
    }
    for block in &function.blocks {
        let mut operands = Vec::new();
        for op in &block.ops {
            operands_of_op(&op.kind, &mut operands);
        }
        operands_of_terminator(&block.terminator, &mut operands);
        handler_values.extend(
            operands
                .into_iter()
                .filter(|value| home.get(value) != Some(&block.id)),
        );
    }

    let mut intervals""")])

steps = {
    'none': [],
    'fixA': [block_fix],
    'fixR': [regalloc],
    'fixAR': [block_fix, regalloc],
    'fixC': [block_fix, region_fix, verifier, regalloc],
}
for step in steps[variant]:
    step()
