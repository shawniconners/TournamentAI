use super::*;
impl Archive {
    /// Phase 8B opens only fresh development catalogs. Migration is a later phase.
    pub fn migrate(_root: PathBuf) -> Result<Value> {
        Err("phase8c_migration_required")
    }
}
