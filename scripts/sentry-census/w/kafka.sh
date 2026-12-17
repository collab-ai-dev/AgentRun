# census: compare=output
# Kafka (/opt/kafka) in KRaft mode on its JVM as user 1000: one node that is broker and controller
# (127.0.0.1:22060, controller 22061), its logs in a private directory, a topic of three partitions,
# 1,000 messages produced with acks=all and consumed back by a group; the count, the sum and the
# group's committed offsets are checked. Each line is a count, a sum or a verdict; the tools' own
# logs (stamped with times) go to files.
export LC_ALL=C
d=$(mktemp -d); pid=; trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; wait; rm -rf "$d"' EXIT
export LOG_DIR="$d/log" KAFKA_HEAP_OPTS="-Xmx512m -Xms512m"; k=/opt/kafka/bin; b=127.0.0.1:22060
cat > "$d/server.properties" <<EOF
process.roles=broker,controller
node.id=1
controller.quorum.voters=1@127.0.0.1:22061
listeners=PLAINTEXT://127.0.0.1:22060,CONTROLLER://127.0.0.1:22061
advertised.listeners=PLAINTEXT://127.0.0.1:22060
controller.listener.names=CONTROLLER
listener.security.protocol.map=PLAINTEXT:PLAINTEXT,CONTROLLER:PLAINTEXT
inter.broker.listener.name=PLAINTEXT
log.dirs=$d/data
num.partitions=3
offsets.topic.replication.factor=1
transaction.state.log.replication.factor=1
transaction.state.log.min.isr=1
group.initial.rebalance.delay.ms=0
EOF
"$k/kafka-storage.sh" format -t "$("$k/kafka-storage.sh" random-uuid)" -c "$d/server.properties" >"$d/format" 2>&1 || { cat "$d/format"; exit 1; }
"$k/kafka-server-start.sh" "$d/server.properties" >"$d/out" 2>&1 & pid=$!
for _ in $(seq 120); do "$k/kafka-broker-api-versions.sh" --bootstrap-server $b >/dev/null 2>&1 && break; sleep 1; done
"$k/kafka-topics.sh" --bootstrap-server $b --create --topic census --partitions 3 --replication-factor 1 2>>"$d/tools.err"
"$k/kafka-topics.sh" --bootstrap-server $b --describe --topic census 2>>"$d/tools.err" | grep -o 'PartitionCount: [0-9]*'
seq 1 1000 | "$k/kafka-console-producer.sh" --bootstrap-server $b --topic census --producer-property acks=all >"$d/produce" 2>&1; echo "produce rc=$?"
"$k/kafka-console-consumer.sh" --bootstrap-server $b --topic census --group census --from-beginning \
  --max-messages 1000 --timeout-ms 90000 >"$d/got" 2>"$d/consumer"; echo "consume rc=$?"
grep -o 'Processed a total of [0-9]* messages' "$d/consumer"
awk '{s += $1} END {print "consumed: " NR " messages, sum " s}' "$d/got"; echo "distinct: $(sort -u "$d/got" | wc -l)"
"$k/kafka-consumer-groups.sh" --bootstrap-server $b --describe --group census 2>/dev/null |
  awk '$2 == "census" {c += $4; e += $5; n++} END {print "group: " n " partitions, committed " c ", end " e}'
kill "$pid"; wait "$pid"; pid=; grep -c 'shut down completed' "$d/log/server.log" 2>/dev/null | sed 's/^[1-9][0-9]*$/broker stopped: yes/' 
