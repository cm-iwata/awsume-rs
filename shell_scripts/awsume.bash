# This script must be sourced — not executed directly — so that the AWS
# environment variables it sets persist in the current shell.
#
# Recommended setup (in ~/.bash_profile or ~/.bashrc):
#   source /Users/iwata.tomoya/Documents/Project/awsume-rs/shell_scripts/awsume.bash
#   alias awsume-rs="source /Users/iwata.tomoya/Documents/Project/awsume-rs/shell_scripts/awsume.bash"
#
# The bare `source` line registers tab-completion at shell startup; the alias
# re-sources the script on every invocation so that args ($@) are forwarded
# here and env exports apply to the calling shell.

[[ "${BASH_SOURCE[0]}" != "${0}" ]] || { >&2 echo "Warning: awsume.bash must be sourced, not executed directly"; exit 1; }

# Tab-completion (idempotent across re-sourcings)
_awsume_rs_complete() {
  local cur="${COMP_WORDS[COMP_CWORD]}"
  COMPREPLY=( $(compgen -W "$(command awsume-rs --complete 2>/dev/null)" -- "$cur") )
}
complete -F _awsume_rs_complete awsume-rs

# Setup-only invocation: sourced with no arguments (e.g. from .bash_profile).
if [ $# -eq 0 ]; then
  return 0
fi

AWSUME_OUTPUT=$(command awsume-rs "$@")
AWSUME_STATUS=$?

if [ $AWSUME_STATUS -ne 0 ] || [ -z "$AWSUME_OUTPUT" ]; then
  [ -n "$AWSUME_OUTPUT" ] && echo "$AWSUME_OUTPUT" >&2
  return $AWSUME_STATUS
fi

read -r AWSUME_FLAG AWSUME_1 AWSUME_2 AWSUME_3 AWSUME_4 AWSUME_5 AWSUME_6 AWSUME_7 <<< "$AWSUME_OUTPUT"
AWSUME_FLAG="${AWSUME_FLAG%$'\r'}"

if [ "$AWSUME_FLAG" = "Unset" ]; then
  unset AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY AWS_SESSION_TOKEN \
        AWS_REGION AWS_DEFAULT_REGION AWS_PROFILE AWS_DEFAULT_PROFILE \
        AWSUME_EXPIRATION AWSUME_PROFILE AWSUME_COMMAND
elif [ "$AWSUME_FLAG" = "Awsume" ]; then
  unset AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY AWS_SESSION_TOKEN \
        AWS_REGION AWS_DEFAULT_REGION AWS_PROFILE AWS_DEFAULT_PROFILE \
        AWSUME_EXPIRATION AWSUME_PROFILE AWSUME_COMMAND
  export AWSUME_COMMAND="$*"
  [ "$AWSUME_1" != "None" ] && export AWS_ACCESS_KEY_ID="$AWSUME_1"
  [ "$AWSUME_2" != "None" ] && export AWS_SECRET_ACCESS_KEY="$AWSUME_2"
  [ "$AWSUME_3" != "None" ] && export AWS_SESSION_TOKEN="$AWSUME_3"
  if [ "$AWSUME_4" != "None" ]; then
    export AWS_REGION="$AWSUME_4"
    export AWS_DEFAULT_REGION="$AWSUME_4"
  fi
  [ "$AWSUME_5" != "None" ] && export AWSUME_PROFILE="$AWSUME_5"
  if [ "$AWSUME_6" != "None" ]; then
    export AWS_PROFILE="$AWSUME_6"
    export AWS_DEFAULT_PROFILE="$AWSUME_6"
  fi
  [ "$AWSUME_7" != "None" ] && export AWSUME_EXPIRATION="$AWSUME_7"
elif [ "$AWSUME_FLAG" = "Listing..." ]; then
  # Goes to stdout so that the list can be piped.
  printf '%s\n' "$AWSUME_OUTPUT"
else
  echo "$AWSUME_OUTPUT" >&2
fi

# --show-commands: everything after the marker line is meant for the user.
if [ "$AWSUME_FLAG" = "Unset" ] || [ "$AWSUME_FLAG" = "Awsume" ]; then
  [[ "$AWSUME_OUTPUT" == *$'\n'* ]] && printf '%s\n' "${AWSUME_OUTPUT#*$'\n'}"
fi

unset AWSUME_OUTPUT AWSUME_FLAG AWSUME_1 AWSUME_2 AWSUME_3 AWSUME_4 AWSUME_5 AWSUME_6 AWSUME_7

return $AWSUME_STATUS
