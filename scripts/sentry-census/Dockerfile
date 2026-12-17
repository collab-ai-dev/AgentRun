# The census image: Ubuntu 24.04 with every program the workloads run. The workloads, their C
# sources, the sentry, the fuzzer and the OCI runtime are not in it; each run stages them beside it.
# Distribution packages, pnpm, Claude Code and Codex are not pinned: build-image.sh records what was
# installed in the image's manifest.
FROM ubuntu:24.04 AS fsstress
ARG http_proxy
ARG https_proxy
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl gcc libc6-dev xz-utils
RUN curl -fsSL --retry 5 -o /ltp.tar.xz \
      https://github.com/linux-test-project/ltp/releases/download/20260930/ltp-full-20260930.tar.xz \
 && echo "b9837481134fa6eabce91c2fba57d96695f81360468f83e11e6982584ad4d29d  /ltp.tar.xz" | sha256sum -c - \
 && mkdir /ltp && tar -C /ltp --strip-components=1 -xJf /ltp.tar.xz \
 && printf '#define HAVE_STRUCT_FILE_HANDLE 1\n#define HAVE_SYS_PRCTL_H 1\n' > /ltp/include/config.h \
 && cd /ltp && gcc -O2 -static -Iinclude -DNO_XFS -D_LARGEFILE64_SOURCE \
      -o /fsstress testcases/kernel/fs/fsstress/fsstress.c

FROM envoyproxy/envoy:v1.32.3@sha256:127e33c48c60be9a148cf9256d52e734ceda28aa344145023933116c7e524beb AS envoy

FROM ubuntu:24.04
ARG http_proxy
ARG https_proxy
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      bash busybox coreutils grep sed findutils tar gzip ripgrep curl ca-certificates git openssh-client \
      openssh-server python3 python3-pip python3-venv nodejs npm gcc make libc6-dev cargo rustc golang-go \
      strace procps iproute2 util-linux less xz-utils \
      postgresql postgresql-contrib mariadb-server mariadb-client redis-server redis-tools nginx mosquitto \
      mosquitto-clients openjdk-17-jre-headless openssl \
 && rm -rf /var/lib/apt/lists/*
RUN npm config set fetch-retries 5 && npm install -g pnpm @anthropic-ai/claude-code @openai/codex \
 && npm cache clean --force
RUN userdel -r ubuntu 2> /dev/null; groupadd -g 1000 user && useradd -m -u 1000 -g 1000 -d /home/user -s /bin/bash user \
 && mkdir -p /home/user/.ssh && ssh-keygen -q -t ed25519 -N '' -f /home/user/.ssh/id_ed25519 \
 && cp /home/user/.ssh/id_ed25519.pub /home/user/.ssh/authorized_keys \
 && printf 'Host localhost\n  StrictHostKeyChecking accept-new\n' > /home/user/.ssh/config \
 && chmod 700 /home/user/.ssh && chmod 600 /home/user/.ssh/* && chown -R 1000:1000 /home/user/.ssh \
 && ssh-keygen -A && mkdir -p /run/sshd /srv
RUN curl -fsSL --retry 5 -o /tmp/kafka.tgz https://archive.apache.org/dist/kafka/3.9.1/kafka_2.13-3.9.1.tgz \
 && echo "1ea204ba73411737a275429ca976d440f007ff0957b90b19be41dc5a4bae52617267769be9f0b5791714d0b3c4c760605bd426faea39edd90763585523fa2cfe  /tmp/kafka.tgz" | sha512sum -c - \
 && mkdir /opt/kafka && tar -C /opt/kafka --strip-components=1 -xzf /tmp/kafka.tgz && rm /tmp/kafka.tgz
RUN curl -fsSL --retry 5 -o /usr/local/bin/gitea https://dl.gitea.com/gitea/1.22.6/gitea-1.22.6-linux-amd64 \
 && echo "fd77f1a0273c85a0950207c1cfa6753a9fa57604e4ab1382484b191cc919ce15  /usr/local/bin/gitea" | sha256sum -c - \
 && chmod 755 /usr/local/bin/gitea
COPY --from=envoy /usr/local/bin/envoy /usr/local/bin/envoy
COPY --from=fsstress /fsstress /usr/local/bin/fsstress
