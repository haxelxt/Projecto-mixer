FROM rust:bookworm

ENV DEBIAN_FRONTEND=noninteractive \
    DISPLAY=:99 \
    SCREEN_WIDTH=1440 \
    SCREEN_HEIGHT=900 \
    SCREEN_DEPTH=24 \
    LIBGL_ALWAYS_SOFTWARE=1 \
    WINIT_UNIX_BACKEND=x11 \
    AUTOEQ_CONTAINER=1 \
    CARGO_TARGET_DIR=/opt/autoeq-target

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    pkg-config \
    libssl-dev \
    libsqlite3-dev \
    libx11-dev \
    libxcursor-dev \
    libxrandr-dev \
    libxi-dev \
    libxinerama-dev \
    libxcb-shape0-dev \
    libxcb-xfixes0-dev \
    libxcb-render0-dev \
    libxkbcommon-dev \
    libxkbcommon-x11-dev \
    libgl1-mesa-dev \
    libgl1-mesa-dri \
    libegl1-mesa-dev \
    mesa-utils \
    libgtk-3-dev \
    xvfb \
    openbox \
    xterm \
    x11vnc \
    novnc \
    websockify \
    ca-certificates \
    curl \
    git \
    && rm -rf /var/lib/apt/lists/*

RUN rustup component add clippy rustfmt

WORKDIR /workspace

COPY .docker/start-desktop.sh /usr/local/bin/start-desktop.sh
RUN chmod +x /usr/local/bin/start-desktop.sh

EXPOSE 6080 5900

ENTRYPOINT ["/usr/local/bin/start-desktop.sh"]
