# This script must be sourced — not executed directly — so that the AWS
# environment variables it sets persist in the current shell.
#
# Run `awsume-rs-configure` to install this script and add the following to
# ~/.zshrc:
#   source /usr/local/bin/awsume.zsh
#   alias awsume-rs='source /usr/local/bin/awsume.zsh'
#
# The bare `source` line registers tab-completion at shell startup; the alias
# re-sources the script on every invocation so that args ($@) are forwarded
# here and env exports apply to the calling shell.

if [[ "$ZSH_EVAL_CONTEXT" == toplevel ]]; then
  print -ru2 -- "Warning: awsume.zsh must be sourced, not executed directly"
  exit 1
fi

# Tab-completion (idempotent across re-sourcings)
_awsume_rs_complete() {
  local expl
  local -a profiles
  profiles=(${(f)"$(command awsume-rs --complete 2>/dev/null)"})
  _wanted profiles expl 'AWS profile' compadd -a profiles
}
_awsume_rs_register_completion() {
  (( ${+functions[compdef]} )) || return 0
  # Zsh expands the alias before completing, which leaves `source` to complete
  # the arguments of awsume.zsh. The name awsume-rs itself is only seen when
  # the COMPLETE_ALIASES option is set. The closing quote stays in the name
  # when the alias has to quote the path.
  compdef _awsume_rs_complete awsume-rs awsume.zsh "awsume.zsh'"
}
if (( ${+functions[compdef]} )); then
  _awsume_rs_register_completion
elif (( $# == 0 )); then
  # `compdef` exists only after `compinit` has run, which may happen later in
  # .zshrc. Try once more just before the first prompt.
  _awsume_rs_precmd() {
    add-zsh-hook -d precmd _awsume_rs_precmd
    unfunction _awsume_rs_precmd
    _awsume_rs_register_completion
  }
  autoload -Uz add-zsh-hook
  add-zsh-hook precmd _awsume_rs_precmd
fi

# Setup-only invocation: sourced with no arguments (e.g. from .zshrc).
if (( $# == 0 )); then
  return 0
fi

# An anonymous function keeps the variables local and shields the code from
# the options of the calling shell; `export` and `unset` still act globally.
() {
  emulate -L zsh

  local output exit_status
  output=$(command awsume-rs "$@")
  exit_status=$?

  if (( exit_status != 0 )) || [[ -z "$output" ]]; then
    [[ -n "$output" ]] && print -ru2 -- "$output"
    return $exit_status
  fi

  local flag key_id secret_key session_token region profile aws_profile expiration
  local IFS=$' \t\r\n'
  read -r flag key_id secret_key session_token region profile aws_profile expiration <<< "$output"

  case "$flag" in
    Unset|Awsume)
      unset AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY AWS_SESSION_TOKEN \
            AWS_REGION AWS_DEFAULT_REGION AWS_PROFILE AWS_DEFAULT_PROFILE \
            AWSUME_EXPIRATION AWSUME_PROFILE AWSUME_COMMAND
      ;;
    Listing...)
      # Goes to stdout so that the list can be piped.
      print -r -- "$output"
      ;;
    *)
      print -ru2 -- "$output"
      ;;
  esac

  if [[ "$flag" == Awsume ]]; then
    export AWSUME_COMMAND="$*"
    [[ "$key_id" != None ]] && export AWS_ACCESS_KEY_ID="$key_id"
    [[ "$secret_key" != None ]] && export AWS_SECRET_ACCESS_KEY="$secret_key"
    [[ "$session_token" != None ]] && export AWS_SESSION_TOKEN="$session_token"
    if [[ "$region" != None ]]; then
      export AWS_REGION="$region"
      export AWS_DEFAULT_REGION="$region"
    fi
    [[ "$profile" != None ]] && export AWSUME_PROFILE="$profile"
    if [[ "$aws_profile" != None ]]; then
      export AWS_PROFILE="$aws_profile"
      export AWS_DEFAULT_PROFILE="$aws_profile"
    fi
    [[ "$expiration" != None ]] && export AWSUME_EXPIRATION="$expiration"
  fi

  # --show-commands: everything after the marker line is meant for the user.
  if [[ "$flag" == (Unset|Awsume) && "$output" == *$'\n'* ]]; then
    print -r -- "${output#*$'\n'}"
  fi

  return 0
} "$@"
