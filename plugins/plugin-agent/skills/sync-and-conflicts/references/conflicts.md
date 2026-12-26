# Resolve a sync safely

1. Confirm source ID, project root, target, component selection, scope and team or local ownership. Inspect both the preview and current Git status.
2. If a managed path has changed, compare its current contents with the last reviewed revision and incoming source. Preserve any user edits separately. Resolve collisions through an agreed rename or merge.
3. For shared configuration, inspect only the managed key. Preserve siblings, disabled servers and environment placeholders. Keep secrets out of logs.
4. Apply the agreed selection and preview again. Expect zero writes, removals and conflicts. Use `--prune` only with an explicitly approved removal list. Avoid deleting lock records to bypass a conflict.
