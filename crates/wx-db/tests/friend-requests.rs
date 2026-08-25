use std::fs;

use rusqlite::{params, Connection};
use tempfile::TempDir;
use wx_db::{FriendRequestQuery, WechatDb, FRIEND_REQUEST_VALIDITY_SECS};

const NOW: i64 = 1_800_000_000;

fn setup_db() -> (TempDir, WechatDb) {
    let temp = TempDir::new().unwrap();
    let root = temp.path().join("db_storage");
    fs::create_dir_all(root.join("contact")).unwrap();
    fs::create_dir_all(root.join("session")).unwrap();
    fs::create_dir_all(root.join("general")).unwrap();

    let contact = Connection::open(root.join("contact/contact.db")).unwrap();
    contact
        .execute_batch(
            "CREATE TABLE contact (
                id INTEGER PRIMARY KEY,
                username TEXT,
                local_type INTEGER,
                alias TEXT,
                encrypt_username TEXT,
                flag INTEGER,
                delete_flag INTEGER,
                verify_flag INTEGER,
                remark TEXT,
                remark_quan_pin TEXT,
                remark_pin_yin_initial TEXT,
                nick_name TEXT,
                pin_yin_initial TEXT,
                quan_pin TEXT,
                big_head_url TEXT,
                small_head_url TEXT,
                head_img_md5 TEXT,
                chat_room_notify INTEGER,
                is_in_chat_room INTEGER,
                description TEXT,
                extra_buffer BLOB,
                chat_room_type INTEGER
            );",
        )
        .unwrap();

    let session = Connection::open(root.join("session/session.db")).unwrap();
    session
        .execute_batch(
            "CREATE TABLE SessionTable (
                username TEXT, sort_timestamp INTEGER, summary TEXT
            );",
        )
        .unwrap();

    let general = Connection::open(root.join("general/general.db")).unwrap();
    general
        .execute_batch(
            "CREATE TABLE FMessageTable (
                user_name_ TEXT,
                type_ INTEGER,
                timestamp_ INTEGER,
                encrypt_user_name_ TEXT,
                content_ TEXT,
                is_sender_ INTEGER,
                ticket_ TEXT,
                scene_ INTEGER,
                fmessage_detail_buf_ TEXT,
                remark_ TEXT,
                label_ids_ TEXT
            );",
        )
        .unwrap();

    for (id, username, local_type, flag, delete_flag, nick_name) in [
        (1, "wxid_pending", 0, 0, 0, "Pending"),
        (2, "wxid_expired", 0, 0, 0, "Expired"),
        (3, "wxid_accepted", 1, 3, 0, "Accepted"),
        (4, "wxid_direction", 0, 0, 0, "Direction"),
        (5, "wxid_latest", 0, 0, 0, "Latest"),
        (6, "wxid_no_ticket", 0, 0, 0, "No Ticket"),
        (7, "wxid_deleted", 0, 0, 1, "Deleted"),
    ] {
        contact
            .execute(
                "INSERT INTO contact (
                    id, username, local_type, alias, encrypt_username, flag, delete_flag,
                    verify_flag, remark, remark_quan_pin, remark_pin_yin_initial, nick_name,
                    pin_yin_initial, quan_pin, big_head_url, small_head_url, head_img_md5,
                    chat_room_notify, is_in_chat_room, description, extra_buffer, chat_room_type
                 ) VALUES (?1, ?2, ?3, '', '', ?4, ?5, 0, '', '', '', ?6, '', '', '',
                           'https://avatar.example/small', '', 0, 0, '', NULL, 0)",
                params![id, username, local_type, flag, delete_flag, nick_name],
            )
            .unwrap();
    }

    let requests = [
        ("wxid_pending", NOW - 100, "new request", 0, "ticket", 3),
        (
            "wxid_expired",
            NOW - FRIEND_REQUEST_VALIDITY_SECS - 1,
            "expired",
            0,
            "ticket",
            30,
        ),
        ("wxid_accepted", NOW - 200, "accepted", 0, "ticket", 3),
        ("wxid_direction", NOW - 300, "incoming", 0, "ticket", 3),
        ("wxid_direction", NOW - 50, "outgoing", 1, "", 3),
        ("wxid_latest", NOW - 400, "older", 0, "ticket", 30),
        ("wxid_latest", NOW - 25, "newest", 0, "ticket", 30),
        ("wxid_no_ticket", NOW - 20, "missing ticket", 0, "", 3),
        ("wxid_deleted", NOW - 10, "deleted", 0, "ticket", 3),
    ];
    for (username, timestamp, content, is_sender, ticket, scene) in requests {
        general
            .execute(
                "INSERT INTO FMessageTable VALUES (
                    ?1, 37, ?2, 'encrypted', ?3, ?4, ?5, ?6, '', '', ''
                )",
                params![username, timestamp, content, is_sender, ticket, scene],
            )
            .unwrap();
    }

    drop(general);
    drop(session);
    drop(contact);
    let db = WechatDb::open(&root).unwrap();
    (temp, db)
}

#[test]
fn returns_only_latest_valid_incoming_unaccepted_requests() {
    let (_temp, db) = setup_db();
    let result = db
        .query_friend_requests(&FriendRequestQuery::new(NOW).limit(20))
        .unwrap();

    assert_eq!(result.items.len(), 2);
    assert_eq!(result.items[0].user_name, "wxid_latest");
    assert_eq!(result.items[0].content, "newest");
    assert_eq!(
        result.items[0].expires_at,
        NOW - 25 + FRIEND_REQUEST_VALIDITY_SECS
    );
    assert_eq!(result.items[0].scene, 30);
    assert_eq!(result.items[1].user_name, "wxid_pending");
    assert_eq!(result.stats.filtered_count, Some(2));
    assert_eq!(result.stats.skipped, 0);
}

#[test]
fn paginates_pending_requests_in_newest_first_order() {
    let (_temp, db) = setup_db();
    let result = db
        .query_friend_requests(&FriendRequestQuery::new(NOW).limit(1).offset(1))
        .unwrap();

    assert_eq!(result.items.len(), 1);
    assert_eq!(result.items[0].user_name, "wxid_pending");
    assert_eq!(result.stats.filtered_count, Some(2));
}
