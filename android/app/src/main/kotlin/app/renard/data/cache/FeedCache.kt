package app.renard.data.cache

import android.content.Context
import androidx.room.Dao
import androidx.room.Database
import androidx.room.Entity
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.PrimaryKey
import androidx.room.Query
import androidx.room.Room
import androidx.room.RoomDatabase
import androidx.room.Transaction
import kotlinx.coroutines.flow.Flow

/** An item of the feed as [filter] shows it, as the server's JSON. */
@Entity(tableName = "feed", primaryKeys = ["filter", "position"])
data class FeedRow(val filter: String, val position: Int, val json: String)

/** How far the feed is loaded: the next page's `before`, null at the end. */
@Entity(tableName = "feed_ends")
data class FeedEnd(@PrimaryKey val filter: String, val nextBefore: String?)

/** Where the user stopped, until the server has it. */
@Entity(tableName = "progress", primaryKeys = ["service", "videoId"])
data class ProgressRow(
    val service: String,
    val videoId: String,
    val position: Long,
    val duration: Long?,
    val watchedAt: Long,
)

@Dao
interface ProgressDao {
    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun put(row: ProgressRow)

    @Query("SELECT * FROM progress ORDER BY watchedAt LIMIT :limit")
    suspend fun oldest(limit: Int): List<ProgressRow>

    /** Forgets a sent row, unless a newer one took its place. */
    @Query("DELETE FROM progress WHERE service = :service AND videoId = :videoId AND watchedAt = :watchedAt")
    suspend fun delete(service: String, videoId: String, watchedAt: Long)

    @Query("DELETE FROM progress")
    suspend fun clear()
}

@Dao
abstract class FeedDao {
    @Query("SELECT json FROM feed WHERE filter = :filter ORDER BY position")
    abstract fun observe(filter: String): Flow<List<String>>

    @Query("SELECT * FROM feed_ends WHERE filter = :filter")
    abstract suspend fun end(filter: String): FeedEnd?

    /** Replaces the feed with its first page. */
    @Transaction
    open suspend fun replace(filter: String, items: List<String>, nextBefore: String?) {
        deleteRows(filter)
        add(filter, 0, items, nextBefore)
    }

    /**
     * Adds the page that was loaded with [before]; dropped if the feed was
     * replaced in the meantime, as it would not fit any more.
     */
    @Transaction
    open suspend fun append(filter: String, before: String, items: List<String>, nextBefore: String?) {
        if (end(filter)?.nextBefore == before) add(filter, count(filter), items, nextBefore)
    }

    @Transaction
    open suspend fun clear() {
        deleteAllRows()
        deleteAllEnds()
    }

    private suspend fun add(filter: String, from: Int, items: List<String>, nextBefore: String?) {
        insert(items.mapIndexed { index, json -> FeedRow(filter, from + index, json) })
        insert(FeedEnd(filter, nextBefore))
    }

    @Insert
    protected abstract suspend fun insert(rows: List<FeedRow>)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    protected abstract suspend fun insert(end: FeedEnd)

    @Query("SELECT count(*) FROM feed WHERE filter = :filter")
    protected abstract suspend fun count(filter: String): Int

    @Query("DELETE FROM feed WHERE filter = :filter")
    protected abstract suspend fun deleteRows(filter: String)

    @Query("DELETE FROM feed")
    protected abstract suspend fun deleteAllRows()

    @Query("DELETE FROM feed_ends")
    protected abstract suspend fun deleteAllEnds()
}

/** The feed as last seen, for a start without network, and unsent progress. */
@Database(entities = [FeedRow::class, FeedEnd::class, ProgressRow::class], version = 3, exportSchema = false)
abstract class FeedCache : RoomDatabase() {
    abstract fun dao(): FeedDao

    abstract fun progress(): ProgressDao

    companion object {
        fun open(context: Context): FeedCache =
            Room.databaseBuilder(context, FeedCache::class.java, "feed.db")
                // Only a cache: a new schema starts empty.
                .fallbackToDestructiveMigration(dropAllTables = true)
                .build()
    }
}
