# Puts a downloaded StickGo.app in place of the running one, after it has quit.
# Run by the app as `bash -c <this text> stickgo-update <arguments>`, so no path
# is ever part of the script and none needs quoting.
pid=$1      # the app to wait for
bundle=$2   # the installed StickGo.app
new=$3      # the checked copy of the new one
trash=$4    # where the old one goes
data=$5     # the app's data folder: log and marker files
job=$6      # the download folder, removed at the end
version=$7  # of the old app
opener=$8   # /usr/bin/open
ticks=$9    # how long to wait at each step, in fifths of a second
shift 9     # the rest: more options for `open`

log() { printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$1" >>"$data/update.log"; }
start() { "$opener" -n "$bundle" "$@"; }

n=0
while kill -0 "$pid" 2>/dev/null; do
    n=$((n + 1))
    if [ "$n" -gt "$ticks" ]; then
        log "программа не закрылась, замена отменена"
        rm -rf "$job"
        exit 1
    fi
    sleep 0.2
done

# The old app is renamed where it is: instant, and just as instant to undo.
old="$(dirname "$bundle")/.StickGo-old-$pid.app"
rm -f "$data/launched" "$data/started"
if ! mv "$bundle" "$old"; then
    log "не удалось убрать старую программу, замена отменена"
    : >"$data/update-failed"
    rm -rf "$job"
    start "$@"
    exit 1
fi

restore() {
    log "замена не удалась ($1), возвращаю прежнюю программу"
    shift
    rm -rf "$bundle"
    mv "$old" "$bundle" || log "прежняя программа осталась здесь: $old"
    : >"$data/update-failed"
    rm -rf "$job"
    start "$@"
    exit 1
}

/usr/bin/ditto "$new" "$bundle" || restore "не скопировалась новая" "$@"
start "$@" --args --updated || restore "новая не открывается" "$@"

# The new app writes `launched` (its process) as soon as it runs and `started`
# once its window is drawn. A crash in between brings the old app back.
n=0
while [ ! -f "$data/started" ]; do
    n=$((n + 1))
    if [ -f "$data/launched" ]; then
        new_pid=$(cat "$data/launched")
        if ! kill -0 "$new_pid" 2>/dev/null && [ ! -f "$data/started" ]; then
            restore "новая закрылась при запуске" "$@"
        fi
        # Alive but slow to draw: leave it be.
        [ "$n" -gt "$ticks" ] && break
    elif [ "$n" -gt "$ticks" ]; then
        restore "новая так и не запустилась" "$@"
    fi
    sleep 0.2
done

mkdir -p "$trash"
kept="StickGo $version ($(date '+%Y-%m-%d %H%M%S') $pid).app"
if mv "$old" "$trash/$kept"; then
    log "программа обновлена, прежняя в Корзине: $kept"
else
    mv "$old" "$(dirname "$bundle")/$kept"
    log "программа обновлена, прежнюю не удалось убрать в Корзину: $kept"
fi
rm -f "$data/launched" "$data/started"
rm -rf "$job"
