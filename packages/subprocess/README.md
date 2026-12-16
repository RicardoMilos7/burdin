# Subprocesses

Load the official package with `use subprocess.{Command, Stdio}`. It supports
process builders, byte pipes, file redirection, pipelines, deadlines, process
groups and jobs, and pseudo-terminals.

The [subprocess guide](../../website/src/content/docs/guide/subprocess.md)
shows how to start a command and capture its output. The
[specification](../../spec/subprocess.md) records stream, deadline, and platform
behavior.

`target/carrot_test_driver s3_subprocess` runs the self-hosted subprocess
fixtures on Linux, macOS, and Windows.
