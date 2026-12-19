# census: compare=output
# Kafka (/opt/kafka) in KRaft mode on its JVM as user 1000: one node that is broker and controller
# (127.0.0.1:19092, controller 19093), its logs in a private directory, a topic of three partitions,
# the numbers 1 to 1,000 produced and consumed back; the count and the sum print. The exit trap stops
# the broker through Kafka's own stop script and waits for it. The tools' own logs (stamped with
# times) are discarded or go to files.
export LC_ALL=C
set -e
d=$(mktemp -d)
k=/opt/kafka/bin
b=127.0.0.1:19092
trap '"$k/kafka-server-stop.sh" >/dev/null 2>&1; wait; cd /; rm -rf "$d"' EXIT
export KAFKA_HEAP_OPTS="-Xms384m -Xmx384m" LOG_DIR="$d/logs"
cat > "$d/server.properties" <<PROPS
process.roles=broker,controller
node.id=1
controller.quorum.voters=1@127.0.0.1:19093
listeners=PLAINTEXT://127.0.0.1:19092,CONTROLLER://127.0.0.1:19093
advertised.listeners=PLAINTEXT://127.0.0.1:19092
controller.listener.names=CONTROLLER
listener.security.protocol.map=CONTROLLER:PLAINTEXT,PLAINTEXT:PLAINTEXT
log.dirs=$d/data
offsets.topic.replication.factor=1
transaction.state.log.replication.factor=1
transaction.state.log.min.isr=1
group.initial.rebalance.delay.ms=0
PROPS
"$k/kafka-storage.sh" format -t "$("$k/kafka-storage.sh" random-uuid)" -c "$d/server.properties" >"$d/format" 2>&1 ||
  { cat "$d/format"; exit 1; }
"$k/kafka-server-start.sh" "$d/server.properties" >"$d/server.out" 2>&1 &
up=no
for _ in $(seq 1 240); do
  if "$k/kafka-topics.sh" --bootstrap-server $b --list >/dev/null 2>&1; then up=yes; break; fi
  sleep 0.5
done
if [ "$up" != yes ]; then
  echo "kafka never answered"
  tail -n 30 "$d/server.out"
  exit 1
fi
"$k/kafka-topics.sh" --bootstrap-server $b --create --topic census --partitions 3 --replication-factor 1 >/dev/null 2>&1
seq 1 1000 | "$k/kafka-console-producer.sh" --bootstrap-server $b --topic census >/dev/null 2>&1
"$k/kafka-console-consumer.sh" --bootstrap-server $b --topic census --from-beginning --max-messages 1000 \
  --timeout-ms 120000 2>/dev/null | sort -n | awk '{n++; s += $1} END {print n, s}'
