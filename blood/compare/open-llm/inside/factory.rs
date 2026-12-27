pub fn model_path(model: &ModelId, models_dir: &Path) -> Result<PathBuf> {
    resolve_local_model_path(model, Some(models_dir))
}
