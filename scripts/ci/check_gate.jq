. as $needs
| if .changes.result != "success" or .docs.result != "success"
  then error("Path selection and repository policy checks must pass")
  else (.changes.outputs.jobs | fromjson) end
| to_entries as $selected
| ($needs | del(.changes, .docs) | keys) as $expected
| if ($selected | map(.key) | sort) != $expected
  then error("Path matrix and gate dependencies disagree")
  else $selected[] end
| . as $job
| (if .value == true then "success"
   elif .value == false then "skipped"
   else error("Missing path selection for " + .key) end) as $expected
| $needs[$job.key].result as $actual
| if $actual == $expected then "\($job.key): \($actual)"
  else error("\($job.key): expected \($expected), got \($actual)") end
