use std::collections::HashSet;

use ncl_compiler_front::Literal;
use ncl_compiler_front::ast::Expr;
use ncl_compiler_front::visit::{literal_ids, walk};
use ncl_object::HeapRootedWord;

use crate::direct::SharedLiterals;
use crate::{Evaluation, RuntimeError};

fn unsupported() -> RuntimeError {
    RuntimeError::Native("too many literal identities while preparing load-time values".into())
}

impl Evaluation<'_> {
    pub(crate) fn prepare_load_time_values(
        &mut self,
        expr: &mut Expr,
        literals: &mut SharedLiterals,
    ) -> Result<(), RuntimeError> {
        let mut ids: HashSet<u32> = literals.literal_objects.keys().copied().collect();
        walk(expr, &mut |node, leaving| {
            self.context.check_control_stack()?;
            if !leaving && let Expr::Constant(literal) = node {
                literal_ids::<RuntimeError, _>(literal, &mut ids, self.context)?;
            }
            Ok::<(), RuntimeError>(())
        })?;
        let mut next = Some(u32::MAX);
        walk(expr, &mut |node, leaving| {
            self.context.check_control_stack()?;
            if leaving && let Expr::LoadTimeValue { form, .. } = node {
                let (value, _) = self.compile_expr(form, literals)?;
                let rooted = HeapRootedWord::new(self.context, value)?;
                let identity = loop {
                    let candidate = next.ok_or_else(unsupported)?;
                    next = candidate.checked_sub(1);
                    if ids.insert(candidate) {
                        break candidate;
                    }
                };
                literals.literal_objects.insert(identity, rooted);
                *node = Expr::Constant(Literal::Object { identity });
            }
            Ok::<(), RuntimeError>(())
        })
    }
}
