# The brain's image: the clarity-brain binary, the four approved prompt files
# and the gate's inputs. Nothing else: no credential, no key, no project, no
# model id. The job definition (job.yaml) supplies every setting, and the
# runtime's service identity supplies the credential.
#
# The build context is not the working tree. deploy.sh stages the committed
# files of HEAD (git archive) and builds from that, so an untracked or ignored
# file can never enter the image.
#
# RUST_VERSION comes from rust-toolchain.toml (deploy.sh reads it).

ARG RUST_VERSION
FROM rust:${RUST_VERSION}-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p clarity-brain
# The user's removal records (lab/runs/*/removed.json, T6.6), every one, in
# their repository layout: the brain blocks the ids they remove.
RUN mkdir -p /removals \
    && cd /src/lab/runs \
    && for f in */removed.json; do mkdir -p "/removals/${f%/*}" && cp "$f" "/removals/$f"; done

# glibc, libgcc and the CA roots, and no shell. The process runs as the
# image's default user so that it can write the mounted state bucket.
FROM gcr.io/distroless/cc-debian12
WORKDIR /app
COPY --from=build /src/target/release/clarity-brain /usr/local/bin/clarity-brain
# The same relative layout as the repository, so the job's path variables read
# like the ones in docs/brain.md. The brain refuses to start unless these five
# files match the hashes the user approved (T6.3 added triage.md;
# brain/tests/prompts.rs checks this list against APPROVED_PROMPTS).
COPY --from=build /src/lab/prompts/distill.md /src/lab/prompts/families.schema.json /src/lab/prompts/system.md /src/lab/prompts/triage.md lab/prompts/
COPY --from=build /src/brain/prompts/submissions.md brain/prompts/
COPY --from=build /src/testset/messages.jsonl /src/testset/allowlist.json testset/
COPY --from=build /removals lab/runs/
ENTRYPOINT ["/usr/local/bin/clarity-brain"]
CMD ["run"]
