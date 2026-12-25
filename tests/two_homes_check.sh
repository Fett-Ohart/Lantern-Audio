#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# "Link with a PC in another home", between two pretend homes that each sit
# behind a pretend router, with a pretend internet between them. Shows which
# kinds of router the two sides can link through, and who has to type the
# other's address. Nothing here touches the real network. Needs root (it
# builds networks of its own), iproute2, iptables and bash.
#
#   sudo bash tests/two_homes_check.sh
#
# Routers:
#   open    lets Link's port in (as with UPnP on, or opened by hand)
#   closed  lets nothing in that wasn't asked for, keeps the port number
#   phone   the same, but picks a new port number for every PC it talks to
set -u
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
[ -n "${LANTERN_TEST_BIN:-}" ] && bin=$LANTERN_TEST_BIN || {
  bin=$(cargo test -p lantern-audio --lib --no-run 2>&1 | sed -n 's/.*(\(.*lantern_audio-[^)]*\)).*/\1/p' | tail -1)
}
[ -x "$bin" ] || { echo "HOMES couldn't find the test program"; exit 1; }
A=81.2.69.160; B=81.2.69.161
fail=0

home() { # run-name side internet-address router
  local n=$1-$2 k=$4
  ip netns add "r$n"; ip netns add "p$n"
  ip -n "w$1" link add "side-$2" type veth peer name wan netns "r$n"
  ip -n "w$1" link set "side-$2" master net up
  ip -n "r$n" addr add "$3/24" dev wan; ip -n "r$n" link set wan up
  ip -n "r$n" link add lan type veth peer name eth0 netns "p$n"
  ip -n "r$n" addr add 192.168.1.1/24 dev lan; ip -n "r$n" link set lan up
  ip -n "p$n" addr add 192.168.1.20/24 dev eth0; ip -n "p$n" link set eth0 up; ip -n "p$n" link set lo up
  ip -n "p$n" route add default via 192.168.1.1
  local t="ip netns exec r$n iptables"
  ip netns exec "r$n" sysctl -qw net.ipv4.ip_forward=1
  $t -P FORWARD DROP; $t -P INPUT DROP
  $t -A FORWARD -i lan -o wan -j ACCEPT
  $t -A FORWARD -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
  if [ "$k" = phone ]; then $t -t nat -A POSTROUTING -o wan -p udp -j MASQUERADE --random-fully
  else $t -t nat -A POSTROUTING -o wan -j MASQUERADE; fi
  if [ "$k" = open ]; then
    $t -t nat -A PREROUTING -i wan -p udp --dport 47801 -j DNAT --to 192.168.1.20
    $t -A FORWARD -i wan -p udp --dport 47801 -j ACCEPT
  fi
}

try() { # router-a router-b who-types(a|b|both) expected(yes|no) name
  local r=$1$2$3 d; d=$(mktemp -d)
  ip netns add "w$r"; ip -n "w$r" link add net type bridge; ip -n "w$r" link set net up
  home "$r" a $A "$1"; home "$r" b $B "$2"
  local ta="" tb=""
  case $3 in a) ta=$B;; b) tb=$A;; both) ta=$B; tb=$A;; esac
  for s in a b; do
    [ $s = a ] && t=$ta || t=$tb
    LANTERN_HOME=$s LANTERN_THEIRS=$t LANTERN_BETWEEN=$d HOME=$d ip netns exec "p$r-$s" "$bin" --ignored --exact \
      link_live::tests::one_of_two_homes --nocapture > "$d/log-$s" 2>&1 &
  done
  wait
  local got=no
  [ "$(cat "$d"/log-? | grep -c '^RESULT . linked true')" = 2 ] && got=yes
  local again=""
  [ $got = yes ] && { [ "$(cat "$d"/log-? | grep -c '^RESULT . again true')" = 2 ] && again=", and again after both restart" || again=", but NOT again after both restart"; }
  echo "HOMES $1 + $2, $3 typing: linked $got$again"
  if [ $got != "$4" ] || [[ $again = *NOT* ]]; then echo "  ^ expected $4"; [ -n "${SHOW:-}" ] && grep -hv "^$" "$d"/log-?; touch "$fails"; fi
  for s in a b; do ip netns del "p$r-$s"; ip netns del "r$r-$s"; done; ip netns del "w$r"; rm -rf "$d"
}
fails=$(mktemp -u)
# All at once: each has networks of its own.
try open   closed b    yes &
try open   phone  b    yes &
try open   phone  a    no  &
try closed closed b    no  &
try closed closed both yes &
try closed phone  both no  &
wait
[ -e "$fails" ] && { rm "$fails"; echo "HOMES FAILED"; exit 1; }
echo "HOMES PASSED"
