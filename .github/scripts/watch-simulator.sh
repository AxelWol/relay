#!/bin/bash
# Writes down what the programs in a simulator do while a check runs. If one of them takes so much
# memory or time that the whole computer would freeze, and with it everything we know about the
# reason, it notes where the program is and ends it.
# Usage: watch-simulator.sh FOLDER &
out=$1
most=3000000 # KB of memory for one program
last=1200    # seconds
start=$SECONDS
look() { ps -Ao pid=,rss=,%cpu=,time=,command= | grep -E '/Relay\.app/|/relay\.app/|WebKit\.(WebContent|GPU|Networking)' | grep -v grep | cut -c1-200; }
while sleep 10; do
  now=$(look)
  { echo "== $((SECONDS - start)) s, load $(sysctl -n vm.loadavg), $(memory_pressure -Q 2> /dev/null | tail -1)"; echo "$now"; } | tee -a "$out/programs.txt"
  pid=$(echo "$now" | awk -v most=$most '$2 > most { print $1; exit }')
  [ -n "$pid" ] || [ $((SECONDS - start)) -lt $last ] || pid=$(echo "$now" | sort -k3 -nr | awk 'NF { print $1; exit }')
  [ -n "$pid" ] || continue
  echo "Program $pid takes too much; this is where it is:"
  perl -e 'alarm shift; exec @ARGV' 60 sample "$pid" 3 -file "$out/sample-$pid.txt" > /dev/null 2>&1
  head -120 "$out/sample-$pid.txt"
  kill -9 "$pid"
done
