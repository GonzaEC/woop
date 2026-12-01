# Woop shell integration for bash.
#
# Loaded with --rcfile in place of ~/.bashrc, which it sources first. Marks
# the prompt, the command and its result with OSC 133 sequences so that Woop
# can group output into command blocks.

# Woop passes a per-session token that every mark carries, so that output
# cannot forge marks. Keep it in a shell variable and remove it from the
# environment before anything else runs, so programs do not inherit it.
# Only hexadecimal digits are kept: the token may be written into PS1, where
# anything else could be expanded.
# Names an environment brought would stay exported.
unset __woop_token __woop_start __woop_end __woop_output __woop_integrated
__woop_token=${WOOP_TOKEN//[^0-9a-f]/}
export -n __woop_token
unset WOOP_TOKEN

if [ -f "$HOME/.bashrc" ]; then
    . "$HOME/.bashrc"
fi

if [ -z "${__woop_integrated-}" ]; then
    __woop_integrated=1
    __woop_prompted= __woop_at_prompt= __woop_pwd= __woop_directory= __woop_prefix= __woop_suffix=
    __woop_status=0 __woop_has_ps0= __woop_ps0=

    # Returns the status it saves, so the user's PROMPT_COMMAND, which runs
    # next, still sees the last command's exit status in $?.
    __woop_save_status() {
        __woop_status=$?
        return "$__woop_status"
    }

    # Percent-encodes $1, byte by byte, so that a directory cannot end or
    # change the mark it is sent in. Called only in a command substitution,
    # so the locale set here stays in that subshell.
    __woop_encode() {
        # Read bytes, not characters. bash 3.2 (macOS) may keep reading
        # characters even so (it ignored `local LC_ALL=C`), which the probe
        # tells: each character's UTF-8 bytes are then encoded here.
        LC_ALL=C
        local text=$1 encoded= char code byte i probe=$'\xc3\xb1' bytes
        local by_character=
        [ "${#probe}" -eq 1 ] && by_character=1
        for (( i = 0; i < ${#text}; i++ )); do
            char=${text:i:1}
            case $char in
                [a-zA-Z0-9.~_/-]) encoded+=$char; continue ;;
            esac
            printf -v code '%d' "'$char"
            if [ -z "$by_character" ] || (( code < 0x80 )); then
                bytes=$(( code & 0xFF ))
            elif (( code < 0x800 )); then
                bytes="$(( 0xC0 | code >> 6 )) $(( 0x80 | (code & 0x3F) ))"
            elif (( code < 0x10000 )); then
                bytes="$(( 0xE0 | code >> 12 )) $(( 0x80 | (code >> 6 & 0x3F) )) $(( 0x80 | (code & 0x3F) ))"
            else
                bytes="$(( 0xF0 | code >> 18 )) $(( 0x80 | (code >> 12 & 0x3F) )) $(( 0x80 | (code >> 6 & 0x3F) )) $(( 0x80 | (code & 0x3F) ))"
            fi
            for byte in $bytes; do
                printf -v char '%%%02X' "$byte"
                encoded+=$char
            done
        done
        printf '%s' "$encoded"
    }

    __woop_end=$'\033]133;B;woop='$__woop_token$'\007'
    __woop_output=$'\033]133;C;woop='$__woop_token$'\007'
    # Older versions never ask to be told what is pasted, so that something
    # they printed did, if it is asked for (ADR 0051).
    # Exported by `set -a`, in the user's configuration.
    export -n __woop_token __woop_end __woop_output
    __woop_pastes=
    if [ "${BASH_VERSINFO[0]}" -lt 4 ] || { [ "${BASH_VERSINFO[0]}" -eq 4 ] && [ "${BASH_VERSINFO[1]}" -lt 4 ]; }; then
        __woop_pastes=';paste=no'
    else
        __woop_has_ps0=1
    fi

    __woop_prompt() {
        if [ -n "$__woop_prompted" ]; then
            printf '\033]133;D;%s;woop=%s\007' "$__woop_status" "$__woop_token"
        fi
        __woop_prompted=1
        __woop_at_prompt=1
        # The current directory, so that new panes open here. Left out when
        # too long for the mark, which would then be dropped as a whole.
        # Encoded again only when it changed, and without a subshell (which
        # costs milliseconds at every prompt) when it holds only characters
        # that need no encoding. The class is spelled out: a range such as
        # a-z may match other letters in some locales.
        if [ "$PWD" != "$__woop_pwd" ]; then
            __woop_pwd=$PWD
            case $PWD in
                *[!abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.~_/-]*)
                    __woop_directory=$(__woop_encode "$PWD") ;;
                *) __woop_directory=$PWD ;;
            esac
        fi
        local directory=$__woop_directory
        if [ "${#directory}" -gt 3800 ]; then
            directory=
        else
            directory=";cwd=$directory"
        fi
        # Take out the marks added at the last prompt, wherever they are now,
        # so that changes others made to the prompt stay (a virtual
        # environment's name), then wrap it again with the current directory.
        # A prompt rebuilt from scratch, or with its own unsigned marks, is
        # simply wrapped: Woop ignores unsigned marks.
        if [ -n "$__woop_prefix" ]; then
            PS1=${PS1/"$__woop_prefix"/}
            PS1=${PS1/"$__woop_suffix"/}
        fi
        # The prompt names variables that hold the marks, which bash expands
        # as it shows it: with the marks themselves, a configuration that
        # exports PS1 would give the token to every program. With the option
        # for that off, the prompt holds them and is not exported.
        __woop_start=$'\033]133;A;woop='$__woop_token$__woop_pastes$directory$'\007'
        export -n __woop_start
        local output=
        [ -n "$__woop_has_ps0" ] && PS0=${PS0-} PS0=${PS0/"$__woop_ps0"/}
        if shopt -q promptvars; then
            __woop_prefix='\[${__woop_start-}\]'
            __woop_suffix='\[${__woop_end-}\]'
            output='${__woop_output-}'
        else
            __woop_prefix='\['$__woop_start'\]'
            __woop_suffix='\['$__woop_end'\]'
            output=$__woop_output
        fi
        PS1=$__woop_prefix${PS1-}$__woop_suffix
        if [ -n "$__woop_has_ps0" ]; then
            # Printed after a command is read and before it runs.
            __woop_ps0=$output
            PS0=$__woop_ps0$PS0
        fi
        shopt -q promptvars || export -n PS1 PS0 __woop_prefix __woop_suffix __woop_ps0
        return "$__woop_status"
    }

    # Set also if it was not, or only some element of an array was.
    PROMPT_COMMAND=${PROMPT_COMMAND-}
    case $(declare -p PROMPT_COMMAND 2>/dev/null) in
    'declare -a'*) __woop_array=1 ;;
    *) __woop_array= ;;
    esac
    # Earlier ones run only the first.
    if [ -n "$__woop_array" ] && { [ "${BASH_VERSINFO[0]}" -gt 5 ] || { [ "${BASH_VERSINFO[0]}" -eq 5 ] && [ "${BASH_VERSINFO[1]}" -ge 1 ]; }; }; then
        # Later versions run every element of an array in turn: the prompt
        # is marked after the last one, once they have changed it.
        PROMPT_COMMAND[0]="__woop_save_status"$'\n'"${PROMPT_COMMAND[0]-}"
        PROMPT_COMMAND+=(__woop_prompt)
    else
        # On lines of their own: it may end in a semicolon.
        PROMPT_COMMAND="__woop_save_status${PROMPT_COMMAND:+$'\n'$PROMPT_COMMAND}"$'\n'"__woop_prompt"
    fi

    if [ -z "$__woop_has_ps0" ] && [ -z "$(trap -p DEBUG)" ]; then
        # Older versions have no PS0; use the DEBUG trap, which runs before
        # every command, and only mark the first one after a prompt. A DEBUG
        # trap the user already set is left alone: commands are then not
        # marked, but the user's configuration keeps working.
        __woop_preexec() {
            if [ -n "$__woop_at_prompt" ]; then
                __woop_at_prompt=
                printf '\033]133;C;woop=%s\007' "$__woop_token"
            fi
        }
        trap '__woop_preexec' DEBUG
    fi
fi
