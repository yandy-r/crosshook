The JSON files in `classic_launch_requests/` capture the output of Classic's
TypeScript builders before YAN-802. Their inputs come from the core
`launch_request` fixtures. The matrix varies the trainer path for each method,
and community captures include the wizard's normalized draft as passed to its
builder. The app test normalizes the known equivalent Serde defaults before comparing raw
wire JSON and treats the default trainer Gamescope object as an inherited setting.
