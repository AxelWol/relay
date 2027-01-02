use crate::*;
use relay_proto::*;
use sqlx::Row;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Blob {
    pub id: BlobId,
    pub channel: ChannelId,
    pub size: i64,
}

impl Store {
    /// Bytes that somebody has uploaded and not deleted.
    pub async fn space_used(&self, by: &UserAddr) -> Result<i64> {
        Ok(sqlx::query_scalar("SELECT coalesce(sum(size), 0)::bigint FROM blobs WHERE uploader = $1").bind(by.to_string()).fetch_one(&self.pool).await?)
    }
    pub async fn add_blob(&self, id: BlobId, channel: ChannelId, by: &UserAddr, size: i64) -> Result<()> {
        if self.space_used(by).await? + size > self.rules.space {
            return Err(StoreError::NoSpace(format!("your files would need more than {} MB; please delete some first", self.rules.space / 1024 / 1024)));
        }
        sqlx::query("INSERT INTO blobs (id,channel_id,uploader,size) VALUES ($1,$2,$3,$4)").bind(id.0).bind(channel.0).bind(by.to_string()).bind(size).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn blob(&self, id: BlobId) -> Result<Blob> {
        let r = sqlx::query("SELECT channel_id,size FROM blobs WHERE id = $1").bind(id.0).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        Ok(Blob { id, channel: ChannelId(r.try_get("channel_id")?), size: r.try_get("size")? })
    }
    /// Uploads that were never attached to a message.
    pub async fn drop_orphan_blobs(&self) -> Result<u64> {
        Ok(sqlx::query("DELETE FROM blobs WHERE event_id IS NULL AND created_at < now() - interval '1 day'").execute(&self.pool).await?.rows_affected())
    }
    pub async fn blob_trash(&self) -> Result<Vec<BlobId>> {
        let v: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM blob_trash LIMIT 1000").fetch_all(&self.pool).await?;
        Ok(v.into_iter().map(BlobId).collect())
    }
    pub async fn trash_emptied(&self, id: BlobId) -> Result<()> {
        sqlx::query("DELETE FROM blob_trash WHERE id = $1").bind(id.0).execute(&self.pool).await?;
        Ok(())
    }
}

impl Store {
    pub async fn drop_blob(&self, id: BlobId) -> Result<()> {
        sqlx::query("DELETE FROM blobs WHERE id = $1").bind(id.0).execute(&self.pool).await?;
        Ok(())
    }
}
