# Two-way link between this shell and 3LA-FileExplorer: every cd is reported
# to the explorer, and it can cd this shell while it waits at a prompt
# (requests made while a command runs apply when it ends).
zmodload zsh/net/socket

_3la_follow() {
  (( _3la_follow_quiet )) && return 0
  local sock=${XDG_RUNTIME_DIR:-/tmp}/3la-fileexplorer.sock fd
  [[ -S $sock && -O $sock ]] || return 0
  zsocket "$sock" 2>/dev/null || return 0
  fd=$REPLY
  print -rn -- "$$"$'\t'"$PWD" >&$fd
  exec {fd}>&-
}

_3la_fe_help() {
  print -r -- "usage: 3LA-FE <command>

  --link      follow this shell two-way and jump to its directory
  --unlink    stop following this shell
  -i          icon view
  -d          detailed list view
  -c          compact list view
  -h, --help  show this list

Views apply to the active tab of the 3LA window that follows terminals."
}

# 3LA-FE --link | --unlink | -i | -d | -c | -h
# Links this shell to 3LA-FileExplorer two-way (or unlinks it), or switches
# the active tab to icon, detailed-list or compact view.
3LA-FE() {
  local sock=${XDG_RUNTIME_DIR:-/tmp}/3la-fileexplorer.sock cmd fd reply
  case $1 in
    --link) cmd=link ;;
    --unlink) cmd=unlink ;;
    -i) cmd='view 0' ;;
    -d) cmd='view 1' ;;
    -c) cmd='view 2' ;;
    -h|--help) _3la_fe_help; return 0 ;;
    *) _3la_fe_help >&2; return 2 ;;
  esac
  if [[ ! -S $sock || ! -O $sock ]] || ! zsocket "$sock" 2>/dev/null; then
    print -u2 "3LA-FE: 3LA-FileExplorer isn't running"
    return 1
  fi
  fd=$REPLY
  print -rn -- "!$cmd"$'\n' >&$fd
  IFS= read -r -t 2 -u $fd reply
  exec {fd}>&-
  [[ $reply == ok ]] && return 0
  print -u2 "3LA-FE: ${reply:-no reply from 3LA-FileExplorer}"
  return 1
}

# Drains queued requests; only the newest one counts.
_3la_follow_recv() {
  local fd dir target
  while zsocket -a -t $1 2>/dev/null; do
    fd=$REPLY
    IFS= read -r -d '' -t 1 -u $fd dir && target=$dir
    exec {fd}<&-
  done
  [[ -n $target && -d $target && $target != $PWD ]] || return 0
  _3la_follow_quiet=1
  builtin cd -- "$target"
  _3la_follow_quiet=0
  zle reset-prompt
  return 0
}

_3la_follow_close() {
  rm -f -- "$_3la_follow_sock"
}

autoload -Uz add-zsh-hook
add-zsh-hook chpwd _3la_follow

if [[ -o interactive && -n $XDG_RUNTIME_DIR ]]; then
  if [[ -n $_3la_follow_lfd ]]; then
    zle -F $_3la_follow_lfd 2>/dev/null
    exec {_3la_follow_lfd}<&-
    unset _3la_follow_lfd
  fi
  _3la_follow_sock=$XDG_RUNTIME_DIR/3la-shell-$$.sock
  rm -f -- "$_3la_follow_sock"
  _3la_follow_umask=$(umask)
  umask 077
  zsocket -l "$_3la_follow_sock" 2>/dev/null
  _3la_follow_rc=$?
  umask $_3la_follow_umask
  if (( _3la_follow_rc == 0 )); then
    _3la_follow_lfd=$REPLY
    zle -N _3la_follow_recv
    zle -F -w $_3la_follow_lfd _3la_follow_recv
    add-zsh-hook zshexit _3la_follow_close
  fi
  unset _3la_follow_umask _3la_follow_rc
fi
