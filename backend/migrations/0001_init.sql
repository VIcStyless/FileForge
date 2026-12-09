-- FileForge Cloud schema. Every row belongs to one user (owner_id) and every
-- query filters by it: users never see each other's data.

CREATE TABLE users (
    id UUID PRIMARY KEY,
    email TEXT NOT NULL,
    display_name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    quota_bytes BIGINT NOT NULL,
    used_bytes BIGINT NOT NULL DEFAULT 0,
    recovery_hashes TEXT[] NOT NULL DEFAULT '{}',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    password_changed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_email ON users (lower(email));

-- Opaque bearer tokens: only their SHA-256 is stored.
CREATE TABLE sessions (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    device_name TEXT NOT NULL,
    platform TEXT NOT NULL,
    ip TEXT,
    user_agent TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX sessions_user ON sessions (user_id);

-- Files and folders. deleted_at != NULL means "in the trash"; trashed_with
-- points at the node whose deletion trashed it (restored together).
CREATE TABLE nodes (
    id UUID PRIMARY KEY,
    owner_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    parent_id UUID REFERENCES nodes(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    is_dir BOOLEAN NOT NULL,
    size BIGINT NOT NULL DEFAULT 0,
    mime TEXT,
    sha256 TEXT,
    version_id UUID,
    favorite BOOLEAN NOT NULL DEFAULT false,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ,
    trashed_with UUID
);
-- No two live items with the same name (case-insensitive) in one folder:
-- uploads can never silently overwrite.
CREATE UNIQUE INDEX nodes_unique_name ON nodes (owner_id, COALESCE(parent_id, '00000000-0000-0000-0000-000000000000'::uuid), lower(name)) WHERE deleted_at IS NULL;
CREATE INDEX nodes_parent ON nodes (owner_id, parent_id) WHERE deleted_at IS NULL;
CREATE INDEX nodes_trash ON nodes (owner_id, trashed_with) WHERE deleted_at IS NOT NULL;
CREATE INDEX nodes_updated ON nodes (owner_id, updated_at DESC) WHERE deleted_at IS NULL;

-- File contents. Copies share a storage key; a blob is deleted only when no
-- version references it any more.
CREATE TABLE versions (
    id UUID PRIMARY KEY,
    node_id UUID NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
    owner_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    size BIGINT NOT NULL,
    sha256 TEXT,
    storage_key TEXT NOT NULL,
    device TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX versions_node ON versions (node_id, created_at DESC);
CREATE INDEX versions_key ON versions (storage_key);

-- Multipart uploads in progress (resumable).
CREATE TABLE uploads (
    id UUID PRIMARY KEY,
    owner_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    parent_id UUID,
    name TEXT NOT NULL,
    size BIGINT NOT NULL,
    mime TEXT,
    on_conflict TEXT NOT NULL,
    storage_key TEXT NOT NULL,
    s3_upload_id TEXT,
    part_size BIGINT NOT NULL,
    part_count INT NOT NULL,
    device TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX uploads_owner ON uploads (owner_id);

-- Share links: only the token's SHA-256 is stored.
CREATE TABLE shares (
    id UUID PRIMARY KEY,
    owner_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    node_id UUID NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    password_hash TEXT,
    expires_at TIMESTAMPTZ,
    max_downloads INT,
    downloads INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at TIMESTAMPTZ
);
CREATE INDEX shares_owner ON shares (owner_id);

CREATE TABLE activity (
    id BIGSERIAL PRIMARY KEY,
    owner_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    node_id UUID,
    action TEXT NOT NULL,
    name TEXT NOT NULL,
    detail TEXT,
    device TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX activity_owner ON activity (owner_id, created_at DESC);
