//! Lowering one codegen unit (`crate::partition`): the bodies a unit's own functions use, and the linkage that lets
//! the units' objects be linked together.

use super::reach::Reach;
use super::{Codegen, GenResult, Glue};
use inkwell::GlobalVisibility;
use inkwell::module::Linkage;
use inkwell::values::{AsValueRef, FunctionValue};

/// Whether anything in the module refers to `function`.
fn used(function: FunctionValue<'_>) -> bool {
    // SAFETY: `function` is a live value of its module.
    unsafe { !inkwell::llvm_sys::core::LLVMGetFirstUse(function.as_value_ref()).is_null() }
}

impl Codegen<'_, '_> {
    /// After the unit's own functions: everything their code uses that no other unit defines for it, until nothing
    /// new is used. That is the glue, and the closures they create, which stay local to the unit; in an optimized
    /// build, the small functions of other units, which the inliner may copy and which are dropped after it; and a
    /// stub for each function nothing reaches that a body still names.
    pub(super) fn partition_uses(&mut self, reach: &Reach) -> GenResult<()> {
        let Some((plan, unit)) = self.partition else { return Ok(()) };
        let program = self.program;
        let mut closures_done = vec![false; program.closures.len()];
        let mut done: Vec<bool> =
            (0..program.functions.len()).map(|i| reach.functions[i] && plan.owner[i] == Some(unit)).collect();
        loop {
            loop {
                let mut any = false;
                while let Some((kind, ty, value)) = self.pending_glue.pop() {
                    match kind {
                        Glue::Drop => self.drop_glue_body(value, &ty)?,
                        Glue::Clone => self.clone_glue_body(value, &ty)?,
                        Glue::Hash => self.hash_glue_body(value, &ty)?,
                    }
                    any = true;
                }
                while let Some((ty, paths, value)) = self.pending_flagged_drops.pop() {
                    self.flagged_drop_body(value, &ty, &paths)?;
                    any = true;
                }
                if !any {
                    break;
                }
            }
            let mut progress = false;
            for (i, clos) in program.closures.iter().enumerate() {
                if closures_done[i] || !(used(self.closure_funcs[i]) || used(self.closure_drops[i])) {
                    continue;
                }
                closures_done[i] = true;
                progress = true;
                self.define_closure_drop(i)?;
                self.closure_body(self.closure_funcs[i], i, clos)?;
            }
            for (i, f) in program.functions.made() {
                if done[i] || !reach.functions[i] || self.is_library_leaf(i) || !used(self.functions[i]) {
                    continue;
                }
                let library_import = self.library_imported.get(i).copied().unwrap_or(false);
                if !library_import && !(self.optimized && plan.small[i]) {
                    continue;
                }
                done[i] = true;
                progress = true;
                self.compiled.push(i);
                self.function(self.functions[i], f)?;
            }
            if !progress && self.pending_glue.is_empty() && self.pending_flagged_drops.is_empty() {
                break;
            }
        }
        for (i, _) in program.functions.made() {
            let value = self.functions[i];
            if !reach.functions[i] && !self.is_library_leaf(i) && value.count_basic_blocks() == 0 && used(value) {
                self.dead_function(value)?;
            }
        }
        Ok(())
    }

    /// Gives the unit's definitions the linkage that lets the units be linked into one program (`crate::partition`):
    ///
    /// - a function another unit owns, compiled here for the inliner, is `available_externally`;
    /// - the runtime's external functions are the first unit's, and the others only see them;
    /// - every variable is `linkonce_odr`, the local ones under a name of the build's own: each unit that uses the
    ///   runtime or the task runtime has the same copy of their state, a program's statics included, and the linker
    ///   keeps one.
    pub(super) fn finish_partition(&mut self) {
        let Some((plan, unit)) = self.partition else { return };
        for (i, _) in self.program.functions.made() {
            let value = self.functions[i];
            let library_owned = self.library_owned.get(i).copied().unwrap_or(false);
            if value.count_basic_blocks() > 0 && plan.owner[i] != Some(unit) && !library_owned {
                value.set_linkage(Linkage::AvailableExternally);
            }
        }
        if unit != 0 {
            for name in &self.runtime_symbols {
                if let Some(function) = self.module.get_function(name)
                    && function.count_basic_blocks() > 0
                    && function.get_linkage() == Linkage::External
                {
                    function.set_linkage(Linkage::AvailableExternally);
                }
            }
        }
        for global in self.module.get_globals() {
            if global.is_constant() || global.get_initializer().is_none() {
                continue;
            }
            // `finish_library_code` has already assigned archive runtime variables to a single owner;
            // preserve its strong definitions instead of turning them into COMDATs.
            if matches!(self.library_code, crate::LibraryCode::Build { .. })
                && global.get_name().to_str().is_ok_and(|name| self.runtime_symbols.contains(name))
            {
                continue;
            }
            match global.get_linkage() {
                Linkage::AvailableExternally | Linkage::Appending => continue,
                Linkage::Internal | Linkage::Private => {
                    let name = format!("{}.{}", plan.prefix, global.get_name().to_string_lossy());
                    global.set_name(&name);
                    global.set_visibility(GlobalVisibility::Hidden);
                }
                _ => {}
            }
            global.set_linkage(Linkage::LinkOnceODR);
            if self.windows {
                // COFF merges a weak definition through its COMDAT.
                let name = global.get_name().to_string_lossy().to_string();
                let comdat = self.module.get_or_insert_comdat(&name);
                comdat.set_selection_kind(inkwell::comdat::ComdatSelectionKind::Any);
                global.set_comdat(comdat);
            }
        }
    }
}
