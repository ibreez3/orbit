use std::ffi::{c_void, CStr, CString};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::raw::c_char;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::database::models::{
    DatabaseImportRequest, DatabaseQueryRequest, DatabaseRestoreRequest,
};
use crate::database::{DatabaseConnectionInput, DatabaseManager, DatabaseStore};
use crate::models::*;
use crate::monitor;
use crate::server_organization::{
    BatchServerTagsInput, FolderDeleteInput, FolderInput, FolderMoveInput, ServerMoveInput,
    ServerPinInput, ServerTagsInput,
};
use crate::sftp;
use crate::sftp::SftpManager;
use crate::ssh;
use crate::{init_logging, OrbitApp};
use tracing::{error, info, warn};

pub type OrbitHostKeyCallback = extern "C" fn(*const c_char);
pub type OrbitDataCallback = extern "C" fn(*const c_char, *const u8, usize, *mut c_void);
pub type OrbitClosedCallback = extern "C" fn(*const c_char, *mut c_void);
pub type OrbitProgressCallback = extern "C" fn(*const c_char, u64, u64, *mut c_void);

#[no_mangle]
pub extern "C" fn orbit_app_new(db_path: *const c_char) -> *mut OrbitApp {
    orbit_app_new_with_error(db_path, ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn orbit_app_new_with_error(db_path: *const c_char, out_error: *mut *mut c_char) -> *mut OrbitApp {
    if !out_error.is_null() { unsafe { *out_error = ptr::null_mut(); } }
    if db_path.is_null() {
        return ptr::null_mut();
    }
    let db_path_str = match unsafe { CStr::from_ptr(db_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return ptr::null_mut(),
    };
    let app_dir = std::path::Path::new(db_path_str)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    init_logging(&app_dir);

    match OrbitApp::new(db_path_str) {
        Ok(app) => Box::into_raw(Box::new(app)),
        Err(error) => {
            if !out_error.is_null() {
                if let Ok(message) = CString::new(error.to_string()) { unsafe { *out_error = message.into_raw(); } }
            }
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_set_host_key_callback(
    app: *mut OrbitApp,
    callback: Option<extern "C" fn(*const c_char)>,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    match app.db.host_keys.set_callback(callback) {
        Ok(()) => 0,
        Err(error) => {
            app.set_error(error.to_string());
            -2
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_resolve_host_key(
    app: *mut OrbitApp,
    request_id: *const c_char,
    trust: bool,
) -> i32 {
    if app.is_null() || request_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let id = match unsafe { CStr::from_ptr(request_id) }.to_str() {
        Ok(id) => id,
        Err(_) => return -1,
    };
    match app.db.host_keys.resolve(&app.db, id, trust) {
        Ok(()) => 0,
        Err(error) => {
            app.set_error(error.to_string());
            -2
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_credential_transform(app: *mut OrbitApp, value: *const c_char, encrypt: bool, out_json: *mut *mut c_char) -> i32 {
    if app.is_null() || value.is_null() || out_json.is_null() { return -1; }
    let app = unsafe { &*app };
    let value = match unsafe { CStr::from_ptr(value) }.to_str() { Ok(value) => value, Err(_) => return -1 };
    let result = if encrypt { app.db.cipher.migrate(value) } else { app.db.cipher.decrypt(value).map_err(anyhow::Error::from) };
    match result {
        Ok(value) => json_to_out(&value, out_json),
        Err(error) => { app.set_error(error.to_string()); -2 }
    }
}

#[no_mangle]
pub extern "C" fn orbit_app_free(app: *mut OrbitApp) {
    if !app.is_null() {
        unsafe { drop(Box::from_raw(app)) };
    }
}

#[no_mangle]
pub extern "C" fn orbit_list_servers(app: *mut OrbitApp, out_json: *mut *mut c_char) -> i32 {
    if app.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    match app.db.list_servers() {
        Ok(servers) => json_to_out(&servers, out_json),
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn orbit_add_server(
    app: *mut OrbitApp,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || json_input.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let input = match parse_json_input::<ServerInput>(json_input) {
        Ok(i) => i,
        Err(_) => return -2,
    };
    match app.db.add_server(&input) {
        Ok(server) => json_to_out(&server, out_json),
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn orbit_update_server(
    app: *mut OrbitApp,
    id: *const c_char,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || id.is_null() || json_input.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let id_str = match unsafe { CStr::from_ptr(id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let input = match parse_json_input::<ServerInput>(json_input) {
        Ok(i) => i,
        Err(_) => return -2,
    };
    match app.db.update_server(id_str, &input) {
        Ok(server) => json_to_out(&server, out_json),
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn orbit_delete_server(app: *mut OrbitApp, id: *const c_char) -> i32 {
    if app.is_null() || id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let id_str = match unsafe { CStr::from_ptr(id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    app.pool.remove(id_str);
    match app.db.delete_server(id_str) {
        Ok(_) => 0,
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn orbit_list_server_organization(
    app: *mut OrbitApp,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if out_json.is_null() {
        app.set_error("服务器组织列表输出指针为空");
        return -1;
    }
    server_organization_json_result(
        app,
        out_json,
        "读取服务器组织",
        app.db.server_organization(),
    )
}

#[no_mangle]
pub extern "C" fn orbit_create_server_folder(
    app: *mut OrbitApp,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if json_input.is_null() || out_json.is_null() {
        app.set_error("创建服务器文件夹参数为空");
        return -1;
    }
    let input = match parse_json_input_with_error::<FolderInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析创建服务器文件夹 JSON 失败: {}", error));
            return -2;
        }
    };
    server_organization_json_result(
        app,
        out_json,
        "创建服务器文件夹",
        app.db.create_server_folder(&input),
    )
}

#[no_mangle]
pub extern "C" fn orbit_rename_server_folder(
    app: *mut OrbitApp,
    folder_id: *const c_char,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if folder_id.is_null() || json_input.is_null() || out_json.is_null() {
        app.set_error("重命名服务器文件夹参数为空");
        return -1;
    }
    let folder_id = match cstr_to_str(folder_id, "文件夹 ID") {
        Ok(folder_id) => folder_id,
        Err(error) => {
            app.set_error(error.to_string());
            return -2;
        }
    };
    let input = match parse_json_input_with_error::<FolderInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析重命名服务器文件夹 JSON 失败: {}", error));
            return -2;
        }
    };
    server_organization_json_result(
        app,
        out_json,
        "重命名服务器文件夹",
        app.db.rename_server_folder(folder_id, &input),
    )
}

#[no_mangle]
pub extern "C" fn orbit_move_server_folder(
    app: *mut OrbitApp,
    folder_id: *const c_char,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if folder_id.is_null() || json_input.is_null() || out_json.is_null() {
        app.set_error("移动服务器文件夹参数为空");
        return -1;
    }
    let folder_id = match cstr_to_str(folder_id, "文件夹 ID") {
        Ok(folder_id) => folder_id,
        Err(error) => {
            app.set_error(error.to_string());
            return -2;
        }
    };
    let input = match parse_json_input_with_error::<FolderMoveInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析移动服务器文件夹 JSON 失败: {}", error));
            return -2;
        }
    };
    server_organization_json_result(
        app,
        out_json,
        "移动服务器文件夹",
        app.db
            .move_server_folder(folder_id, input.parent_id.as_deref(), input.sort_order),
    )
}

#[no_mangle]
pub extern "C" fn orbit_delete_server_folder(
    app: *mut OrbitApp,
    folder_id: *const c_char,
    json_input: *const c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if folder_id.is_null() || json_input.is_null() {
        app.set_error("删除服务器文件夹参数为空");
        return -1;
    }
    let folder_id = match cstr_to_str(folder_id, "文件夹 ID") {
        Ok(folder_id) => folder_id,
        Err(error) => {
            app.set_error(error.to_string());
            return -2;
        }
    };
    let input = match parse_json_input_with_error::<FolderDeleteInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析删除服务器文件夹 JSON 失败: {}", error));
            return -2;
        }
    };
    server_organization_status_result(
        app,
        "删除服务器文件夹",
        app.db.delete_server_folder(
            folder_id,
            input.destination_folder_id.as_deref(),
            input.delete_servers,
        ),
    )
}

#[no_mangle]
pub extern "C" fn orbit_create_server_tag(
    app: *mut OrbitApp,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if json_input.is_null() || out_json.is_null() {
        app.set_error("创建服务器标签参数为空");
        return -1;
    }
    let name = match parse_json_input_with_error::<String>(json_input) {
        Ok(name) => name,
        Err(error) => {
            app.set_error(format!("解析创建服务器标签 JSON 失败: {}", error));
            return -2;
        }
    };
    server_organization_json_result(
        app,
        out_json,
        "创建服务器标签",
        app.db.create_server_tag(&name),
    )
}

#[no_mangle]
pub extern "C" fn orbit_delete_server_tag(app: *mut OrbitApp, tag_id: *const c_char) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if tag_id.is_null() {
        app.set_error("删除服务器标签参数为空");
        return -1;
    }
    let tag_id = match cstr_to_str(tag_id, "标签 ID") {
        Ok(tag_id) => tag_id,
        Err(error) => {
            app.set_error(error.to_string());
            return -2;
        }
    };
    server_organization_status_result(app, "删除服务器标签", app.db.delete_server_tag(tag_id))
}

#[no_mangle]
pub extern "C" fn orbit_set_server_tags(
    app: *mut OrbitApp,
    server_id: *const c_char,
    json_input: *const c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if server_id.is_null() || json_input.is_null() {
        app.set_error("设置服务器标签参数为空");
        return -1;
    }
    let server_id = match cstr_to_str(server_id, "服务器 ID") {
        Ok(server_id) => server_id,
        Err(error) => {
            app.set_error(error.to_string());
            return -2;
        }
    };
    let input = match parse_json_input_with_error::<ServerTagsInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析设置服务器标签 JSON 失败: {}", error));
            return -2;
        }
    };
    server_organization_status_result(
        app,
        "设置服务器标签",
        app.db.set_server_tags(server_id, &input.tag_ids),
    )
}

#[no_mangle]
pub extern "C" fn orbit_batch_update_server_tags(
    app: *mut OrbitApp,
    json_input: *const c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if json_input.is_null() {
        app.set_error("批量设置服务器标签参数为空");
        return -1;
    }
    let input = match parse_json_input_with_error::<BatchServerTagsInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析批量设置服务器标签 JSON 失败: {}", error));
            return -2;
        }
    };
    server_organization_status_result(
        app,
        "批量设置服务器标签",
        app.db
            .batch_update_server_tags(&input.server_ids, &input.add_tag_ids, &input.remove_tag_ids)
            .map(|_| ()),
    )
}

#[no_mangle]
pub extern "C" fn orbit_move_server(
    app: *mut OrbitApp,
    server_id: *const c_char,
    json_input: *const c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if server_id.is_null() || json_input.is_null() {
        app.set_error("移动服务器参数为空");
        return -1;
    }
    let server_id = match cstr_to_str(server_id, "服务器 ID") {
        Ok(server_id) => server_id,
        Err(error) => {
            app.set_error(error.to_string());
            return -2;
        }
    };
    let input = match parse_json_input_with_error::<ServerMoveInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析移动服务器 JSON 失败: {}", error));
            return -2;
        }
    };
    server_organization_status_result(
        app,
        "移动服务器",
        app.db.move_server(server_id, input.folder_id.as_deref()),
    )
}

#[no_mangle]
pub extern "C" fn orbit_set_server_pin(
    app: *mut OrbitApp,
    server_id: *const c_char,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if server_id.is_null() || json_input.is_null() || out_json.is_null() {
        app.set_error("设置服务器置顶参数为空");
        return -1;
    }
    let server_id = match cstr_to_str(server_id, "服务器 ID") {
        Ok(server_id) => server_id,
        Err(error) => {
            app.set_error(error.to_string());
            return -2;
        }
    };
    let input = match parse_json_input_with_error::<ServerPinInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析设置服务器置顶 JSON 失败: {}", error));
            return -2;
        }
    };
    server_organization_json_result(
        app,
        out_json,
        "设置服务器置顶",
        app.db
            .set_server_pin(server_id, input.is_pinned, input.pin_order),
    )
}

#[no_mangle]
pub extern "C" fn orbit_list_credential_groups(
    app: *mut OrbitApp,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    match app.db.list_credential_groups() {
        Ok(groups) => json_to_out(&groups, out_json),
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn orbit_add_credential_group(
    app: *mut OrbitApp,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || json_input.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let input = match parse_json_input::<CredentialGroupInput>(json_input) {
        Ok(i) => i,
        Err(_) => return -2,
    };
    match app.db.add_credential_group(&input) {
        Ok(group) => json_to_out(&group, out_json),
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn orbit_update_credential_group(
    app: *mut OrbitApp,
    id: *const c_char,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || id.is_null() || json_input.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let id_str = match unsafe { CStr::from_ptr(id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let input = match parse_json_input::<CredentialGroupInput>(json_input) {
        Ok(i) => i,
        Err(_) => return -2,
    };
    match app.db.update_credential_group(id_str, &input) {
        Ok(group) => json_to_out(&group, out_json),
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn orbit_delete_credential_group(app: *mut OrbitApp, id: *const c_char) -> i32 {
    if app.is_null() || id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let id_str = match unsafe { CStr::from_ptr(id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    match app.db.delete_credential_group(id_str) {
        Ok(_) => 0,
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn orbit_db_list_connections(app: *mut OrbitApp, out_json: *mut *mut c_char) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if out_json.is_null() {
        app.set_error("数据库连接列表输出指针为空");
        return -1;
    }
    match DatabaseStore::list_connections(&app.db) {
        Ok(connections) => {
            let code = json_to_out(&connections, out_json);
            if code != 0 {
                app.set_error("序列化数据库连接列表失败");
            }
            code
        }
        Err(e) => {
            app.set_error(format!("读取数据库连接列表失败: {}", e));
            -2
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_db_add_connection(
    app: *mut OrbitApp,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if json_input.is_null() || out_json.is_null() {
        app.set_error("数据库连接新增参数为空");
        return -1;
    }
    let input = match parse_json_input_with_error::<DatabaseConnectionInput>(json_input) {
        Ok(input) => input,
        Err(e) => {
            app.set_error(format!("解析数据库连接新增 JSON 失败: {}", e));
            return -2;
        }
    };
    match DatabaseStore::add_connection(&app.db, &input) {
        Ok(connection) => {
            let code = json_to_out(&connection, out_json);
            if code != 0 {
                app.set_error("序列化新增数据库连接失败");
            }
            code
        }
        Err(e) => {
            app.set_error(format!("新增数据库连接失败: {}", e));
            -3
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_db_update_connection(
    app: *mut OrbitApp,
    id: *const c_char,
    json_input: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if id.is_null() || json_input.is_null() || out_json.is_null() {
        app.set_error("数据库连接更新参数为空");
        return -1;
    }
    let id_str = match unsafe { CStr::from_ptr(id) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            app.set_error(format!("数据库连接 ID 不是有效 UTF-8: {}", e));
            return -2;
        }
    };
    let input = match parse_json_input_with_error::<DatabaseConnectionInput>(json_input) {
        Ok(input) => input,
        Err(e) => {
            app.set_error(format!("解析数据库连接更新 JSON 失败: {}", e));
            return -3;
        }
    };
    match DatabaseStore::update_connection(&app.db, id_str, &input) {
        Ok(connection) => {
            let code = json_to_out(&connection, out_json);
            if code != 0 {
                app.set_error("序列化更新数据库连接失败");
            }
            code
        }
        Err(e) => {
            app.set_error(format!("更新数据库连接失败: {}", e));
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_db_delete_connection(app: *mut OrbitApp, id: *const c_char) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if id.is_null() {
        app.set_error("数据库连接删除 ID 为空");
        return -1;
    }
    let id_str = match unsafe { CStr::from_ptr(id) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            app.set_error(format!("数据库连接 ID 不是有效 UTF-8: {}", e));
            return -2;
        }
    };
    match DatabaseStore::delete_connection(&app.db, id_str) {
        Ok(_) => 0,
        Err(e) => {
            app.set_error(format!("删除数据库连接失败: {}", e));
            -3
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_db_list_backup_records(
    app: *mut OrbitApp,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if out_json.is_null() {
        app.set_error("数据库备份记录输出指针为空");
        return -1;
    }
    match DatabaseStore::list_backup_records(&app.db) {
        Ok(records) => {
            let code = json_to_out(&records, out_json);
            if code != 0 {
                app.set_error("序列化数据库备份记录失败");
            }
            code
        }
        Err(e) => {
            app.set_error(format!("读取数据库备份记录失败: {}", e));
            -2
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_db_test_connection(
    app: *mut OrbitApp,
    id: *const c_char,
    install_sqlite: bool,
    out_json: *mut *mut c_char,
) -> i32 {
    database_json_operation(app, out_json, |app| {
        let id = cstr_to_str(id, "数据库连接 ID")?;
        DatabaseManager::test_connection(&app.db, &app.pool, id, install_sqlite)
    })
}

#[no_mangle]
pub extern "C" fn orbit_db_request(app: *mut OrbitApp, action: *const c_char, args: *const c_char, out_json: *mut *mut c_char) -> i32 {
    database_json_operation(app, out_json, |app| {
        let action = cstr_to_str(action, "数据库操作")?;
        let mut args = parse_json_input_with_error::<serde_json::Value>(args).map_err(anyhow::Error::msg)?;
        if action == "database.agent_query" {
            if let Some(obj) = args.as_object_mut() {
                if !obj.contains_key("redact_secrets") {
                    obj.insert(
                        "redact_secrets".to_string(),
                        serde_json::Value::Bool(app.agent_redact_secrets.load(std::sync::atomic::Ordering::Relaxed)),
                    );
                }
            }
        }
        DatabaseManager::request(&app.db, &app.pool, action, &args)
    })
}

#[no_mangle]
pub extern "C" fn orbit_db_list_schema(
    app: *mut OrbitApp,
    connection_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    database_json_operation(app, out_json, |app| {
        let connection_id = cstr_to_str(connection_id, "数据库连接 ID")?;
        DatabaseManager::list_schema(&app.db, &app.pool, connection_id)
    })
}

#[no_mangle]
pub extern "C" fn orbit_db_execute(
    app: *mut OrbitApp,
    connection_id: *const c_char,
    json_request: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    database_json_operation(app, out_json, |app| {
        let connection_id = cstr_to_str(connection_id, "数据库连接 ID")?;
        if json_request.is_null() {
            return Err(anyhow::anyhow!("数据库查询请求为空"));
        }
        let request = parse_json_input_with_error::<DatabaseQueryRequest>(json_request)
            .map_err(anyhow::Error::msg)?;
        DatabaseManager::execute(&app.db, &app.pool, connection_id, &request)
    })
}

#[no_mangle]
pub extern "C" fn orbit_db_backup(
    app: *mut OrbitApp,
    connection_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    database_json_operation(app, out_json, |app| {
        let connection_id = cstr_to_str(connection_id, "数据库连接 ID")?;
        DatabaseManager::backup(&app.db, &app.pool, connection_id)
    })
}

#[no_mangle]
pub extern "C" fn orbit_db_restore(
    app: *mut OrbitApp,
    json_request: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    database_json_operation(app, out_json, |app| {
        if json_request.is_null() {
            return Err(anyhow::anyhow!("数据库恢复请求为空"));
        }
        let request = parse_json_input_with_error::<DatabaseRestoreRequest>(json_request)
            .map_err(anyhow::Error::msg)?;
        DatabaseManager::restore(&app.db, &app.pool, &request)
    })
}

#[no_mangle]
pub extern "C" fn orbit_db_prepare_import(
    app: *mut OrbitApp,
    backup_path: *const c_char,
    target_connection_id: *const c_char,
    mode: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    database_json_operation(app, out_json, |app| {
        let backup_path = cstr_to_str(backup_path, "备份路径")?;
        let target_connection_id = cstr_to_str(target_connection_id, "目标数据库连接 ID")?;
        let mode = cstr_to_str(mode, "导入模式")?;
        DatabaseManager::prepare_import(&app.db, backup_path, target_connection_id, mode)
    })
}

#[no_mangle]
pub extern "C" fn orbit_db_run_import(
    app: *mut OrbitApp,
    json_request: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    database_json_operation(app, out_json, |app| {
        if json_request.is_null() {
            return Err(anyhow::anyhow!("数据库导入请求为空"));
        }
        let request = parse_json_input_with_error::<DatabaseImportRequest>(json_request)
            .map_err(anyhow::Error::msg)?;
        DatabaseManager::run_import(&app.db, &request)
    })
}

#[no_mangle]
pub extern "C" fn orbit_test_connection(app: *mut OrbitApp, json_input: *const c_char) -> i32 {
    if app.is_null() || json_input.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let input = match parse_json_input::<ServerInput>(json_input) {
        Ok(i) => i,
        Err(_) => return -2,
    };
    let server = Server {
        id: String::new(),
        name: input.name.clone(),
        host: input.host.clone(),
        port: input.port.unwrap_or(22),
        group_name: String::new(),
        auth_type: input.auth_type.clone().unwrap_or_else(|| "password".into()),
        username: input.username.clone(),
        password: input.password.clone().unwrap_or_default(),
        private_key: input.private_key.clone().unwrap_or_default(),
        key_source: input.key_source.clone().unwrap_or_else(|| "content".into()),
        key_file_path: input.key_file_path.clone().unwrap_or_default(),
        key_passphrase: input.key_passphrase.clone().unwrap_or_default(),
        credential_group_id: input.credential_group_id.clone().unwrap_or_default(),
        jump_server_id: input.jump_server_id.clone().unwrap_or_default(),
        proxy_type: input.proxy_type.clone().unwrap_or_default(),
        proxy_host: input.proxy_host.clone().unwrap_or_default(),
        proxy_port: input.proxy_port.unwrap_or(0),
        proxy_username: input.proxy_username.clone().unwrap_or_default(),
        proxy_password: input.proxy_password.clone().unwrap_or_default(),
        folder_id: input.folder_id.clone(),
        is_pinned: false,
        pin_order: None,
        last_connected_at: None,
        last_attempted_at: None,
        last_connection_result: None,
        last_connection_error: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    app.clear_error();
    match crate::transport::create_session(&server, &app.db) {
        Ok(guard) => {
            if guard.session.authenticated() {
                1
            } else {
                0
            }
        }
        Err(error) => {
            app.set_error(error.to_string());
            0
        }
    }
}

fn record_connection_attempt(app: &OrbitApp, server_id: &str) {
    if let Err(error) = app.db.mark_connection_attempt(server_id) {
        warn!(server_id, error = %error, "记录 SSH 连接尝试失败");
    }
}

fn record_connection_success(app: &OrbitApp, server_id: &str) {
    if let Err(error) = app.db.mark_connection_success(server_id) {
        warn!(server_id, error = %error, "记录 SSH 连接成功失败");
    }
}

fn record_connection_failure(
    app: &OrbitApp,
    server_id: &str,
    error: impl std::fmt::Display,
) -> String {
    let summary = crate::db::sanitize_connection_error(&error.to_string());
    if let Err(write_error) = app.db.mark_connection_failure(server_id, &summary) {
        warn!(server_id, error = %write_error, "记录 SSH 连接失败失败");
    }
    summary
}

fn fail_connection(
    app: &OrbitApp,
    server_id: &str,
    status: i32,
    error: impl std::fmt::Display,
) -> i32 {
    app.set_error(record_connection_failure(app, server_id, error));
    status
}

fn connect_server_session(
    app: &OrbitApp,
    server: Server,
    pool_key: Option<String>,
    temporary: Option<ssh::TemporarySessionDescriptor>,
    data_cb: OrbitDataCallback,
    closed_cb: OrbitClosedCallback,
    userdata: *mut c_void,
) -> anyhow::Result<String> {
    let userdata = userdata as usize;
    let ffi_data_cb: ssh::DataCallback = Box::new(move |session_id: &str, data: &[u8]| {
        let c_session_id = match CString::new(session_id) {
            Ok(value) => value,
            Err(_) => return,
        };
        data_cb(
            c_session_id.as_ptr(),
            data.as_ptr(),
            data.len(),
            userdata as *mut c_void,
        );
    });
    let ffi_closed_cb: ssh::ClosedCallback = Box::new(move |session_id: &str| {
        let c_session_id = match CString::new(session_id) {
            Ok(value) => value,
            Err(_) => return,
        };
        closed_cb(c_session_id.as_ptr(), userdata as *mut c_void);
    });
    crate::service::connect_server_session(app, server, pool_key, temporary, ffi_data_cb, ffi_closed_cb)
}

#[no_mangle]
pub extern "C" fn orbit_connect_ssh(
    app: *mut OrbitApp,
    server_id: *const c_char,
    data_cb: OrbitDataCallback,
    closed_cb: OrbitClosedCallback,
    userdata: *mut std::ffi::c_void,
    out_session_id: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || out_session_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let sid_str = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            app.set_error(format!("服务器 ID 不是有效 UTF-8: {}", e));
            return -2;
        }
    };
    record_connection_attempt(app, sid_str);
    let server = match app.db.get_server(sid_str) {
        Ok(s) => s,
        Err(e) => {
            return fail_connection(
                app,
                sid_str,
                -3,
                format!("服务器配置不存在或读取失败: {}", e),
            );
        }
    };
    let pool_key = Some(server.id.clone());
    match connect_server_session(app, server, pool_key, None, data_cb, closed_cb, userdata) {
        Ok(session_id) => {
            let c_session_id = CString::new(session_id).unwrap_or_default();
            unsafe { *out_session_id = c_session_id.into_raw() };
            record_connection_success(app, sid_str);
            0
        }
        Err(error) => fail_connection(app, sid_str, -5, error),
    }
}

#[no_mangle]
pub extern "C" fn orbit_connect_ssh_temporary(
    app: *mut OrbitApp,
    json_input: *const c_char,
    data_cb: OrbitDataCallback,
    closed_cb: OrbitClosedCallback,
    userdata: *mut c_void,
    out_session_id: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if json_input.is_null() || out_session_id.is_null() {
        app.set_error("临时 SSH 连接参数为空");
        return -1;
    }
    let input = match parse_json_input_with_error::<TemporaryConnectionInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析临时 SSH 连接 JSON 失败: {}", error));
            return -2;
        }
    };
    if let Err(error) = app.db.validate_temporary_connection(&input) {
        app.set_error(format!("临时 SSH 连接参数无效: {}", error));
        return -3;
    }

    let descriptor = ssh::TemporarySessionDescriptor::from_input(&input);
    let runtime_id = format!("temporary:{}", uuid::Uuid::new_v4());
    let server = input.to_temporary_server(runtime_id);
    match connect_server_session(
        app,
        server,
        None,
        Some(descriptor),
        data_cb,
        closed_cb,
        userdata,
    ) {
        Ok(session_id) => {
            let c_session_id = CString::new(session_id).unwrap_or_default();
            unsafe { *out_session_id = c_session_id.into_raw() };
            0
        }
        Err(error) => {
            app.set_error(crate::db::sanitize_connection_error(&error.to_string()));
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_promote_temporary_server(
    app: *mut OrbitApp,
    session_id: *const c_char,
    json_input: *const c_char,
    out_server_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if session_id.is_null() || json_input.is_null() || out_server_json.is_null() {
        app.set_error("临时服务器提升参数为空");
        return -1;
    }
    let session_id = match cstr_to_str(session_id, "临时会话 ID") {
        Ok(session_id) => session_id,
        Err(error) => {
            app.set_error(error.to_string());
            return -2;
        }
    };
    let input = match parse_json_input_with_error::<PromoteTemporaryServerInput>(json_input) {
        Ok(input) => input,
        Err(error) => {
            app.set_error(format!("解析临时服务器提升 JSON 失败: {}", error));
            return -2;
        }
    };

    let manager = match app.ssh.lock() {
        Ok(manager) => manager,
        Err(error) => {
            app.set_error(format!("SSH 会话管理器锁定失败: {}", error));
            return -3;
        }
    };
    let descriptor = match manager.temporary_descriptor(session_id) {
        Ok(descriptor) => descriptor,
        Err(error) => {
            app.set_error(error.to_string());
            return -3;
        }
    };
    let result = app.db.promote_temporary_server(&descriptor, &input);
    drop(manager);

    match result {
        Ok(server) => {
            let code = json_to_out(&server, out_server_json);
            if code != 0 {
                app.set_error("序列化已保存服务器失败");
            }
            code
        }
        Err(error) => {
            app.set_error(crate::db::sanitize_connection_error(&error.to_string()));
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_get_last_error(app: *mut OrbitApp, out_error: *mut *mut c_char) -> i32 {
    if app.is_null() || out_error.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    match app.last_error() {
        Some(message) => {
            let c_message = CString::new(message).unwrap_or_default();
            unsafe { *out_error = c_message.into_raw() };
            0
        }
        None => {
            unsafe { *out_error = ptr::null_mut() };
            0
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_spawn_channel(
    app: *mut OrbitApp,
    existing_session_id: *const c_char,
    data_cb: OrbitDataCallback,
    closed_cb: OrbitClosedCallback,
    userdata: *mut std::ffi::c_void,
    out_channel_id: *mut *mut c_char,
) -> i32 {
    if app.is_null() || existing_session_id.is_null() || out_channel_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let existing_sid = match unsafe { CStr::from_ptr(existing_session_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let channel_id = uuid::Uuid::new_v4().to_string();
    let cid_for_cb = channel_id.clone();
    let ud = userdata as usize;

    let data_cb: ssh::DataCallback = Box::new(move |sid: &str, data: &[u8]| {
        let c_sid = match CString::new(sid) {
            Ok(s) => s,
            Err(_) => return,
        };
        data_cb(c_sid.as_ptr(), data.as_ptr(), data.len(), ud as *mut c_void);
    });

    let closed_cb: ssh::ClosedCallback = Box::new(move |sid: &str| {
        let c_sid = match CString::new(sid) {
            Ok(s) => s,
            Err(_) => return,
        };
        closed_cb(c_sid.as_ptr(), ud as *mut c_void);
    });

    match ssh::SshManager::spawn_channel_unlocked(
        &app.ssh,
        existing_sid,
        &channel_id,
        data_cb,
        closed_cb,
    ) {
        Ok(_) => {
            let c_id = CString::new(cid_for_cb).unwrap_or_default();
            unsafe { *out_channel_id = c_id.into_raw() };
            0
        }
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_write_ssh(
    app: *mut OrbitApp,
    session_id: *const c_char,
    data: *const u8,
    data_len: usize,
) -> i32 {
    if app.is_null() || session_id.is_null() || data.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(session_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let buf = unsafe { std::slice::from_raw_parts(data, data_len) };
    let handle = {
        let mgr = match app.ssh.lock() {
            Ok(m) => m,
            Err(_) => return -3,
        };
        match mgr.channel_handle(sid) {
            Ok(h) => h,
            Err(_) => return -4,
        }
    };
    match handle.write(buf) {
        Ok(_) => 0,
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_resize_ssh(
    app: *mut OrbitApp,
    session_id: *const c_char,
    cols: u32,
    rows: u32,
) -> i32 {
    if app.is_null() || session_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(session_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let handle = {
        let mgr = match app.ssh.lock() {
            Ok(m) => m,
            Err(_) => return -3,
        };
        match mgr.channel_handle(sid) {
            Ok(h) => h,
            Err(_) => return -4,
        }
    };
    match handle.resize(cols, rows) {
        Ok(_) => 0,
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_disconnect_ssh(app: *mut OrbitApp, session_id: *const c_char) -> i32 {
    if app.is_null() || session_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(session_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let work = {
        let mut mgr = match app.ssh.lock() {
            Ok(m) => m,
            Err(_) => return -3,
        };
        mgr.take_disconnect_work(sid)
    };
    work.finish();
    0
}

#[no_mangle]
pub extern "C" fn orbit_get_ssh_traffic(
    app: *mut OrbitApp,
    session_id: *const c_char,
    out_read: *mut u64,
    out_written: *mut u64,
) -> i32 {
    if app.is_null() || session_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(session_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let handle = {
        let mgr = match app.ssh.lock() {
            Ok(m) => m,
            Err(_) => return -3,
        };
        match mgr.channel_handle(sid) {
            Ok(h) => h,
            Err(_) => return -4,
        }
    };
    let stats = handle.traffic();
    if !out_read.is_null() {
        unsafe { *out_read = stats.bytes_read };
    }
    if !out_written.is_null() {
        unsafe { *out_written = stats.bytes_written };
    }
    0
}

#[no_mangle]
pub extern "C" fn orbit_sftp_list_full(
    app: *mut OrbitApp,
    server_id: *const c_char,
    path: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || path.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let path_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    match SftpManager::list_dir_full(&app.pool, &server, &app.db, path_str) {
        Ok(entries) => json_to_out(&entries, out_json),
        Err(error) => { app.set_error(error.to_string()); -4 },
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_reserve_transfer(app: *mut OrbitApp, out_json: *mut *mut c_char) -> i32 {
    if app.is_null() || out_json.is_null() { return -1; }
    match unsafe { &*app }.transfers.reserve() { Ok(id) => json_to_out(&id, out_json), Err(_) => -2 }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_cancel_transfer(app: *mut OrbitApp, id: *const c_char) -> i32 {
    if app.is_null() || id.is_null() { return -1; }
    let id = match unsafe { CStr::from_ptr(id) }.to_str() { Ok(id) => id, Err(_) => return -1 };
    match unsafe { &*app }.transfers.cancel(id) { Ok(()) => 0, Err(_) => -2 }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_transfer(app: *mut OrbitApp, json: *const c_char, progress_cb: OrbitProgressCallback, userdata: *mut c_void, out_error: *mut *mut c_char) -> i32 {
    if app.is_null() || json.is_null() || out_error.is_null() { return -1; }
    unsafe { *out_error = ptr::null_mut(); }
    let app = unsafe { &*app };
    let request = match parse_json_input::<crate::sftp_transfer::TransferRequest>(json) { Ok(request) => request, Err(_) => return -1 };
    let control = match app.transfers.start(&request.id) {
        Ok(control) => control,
        Err(error) => {
            if let Ok(message) = CString::new(error.to_string()) { unsafe { *out_error = message.into_raw(); } }
            return -4;
        }
    };
    let result = (|| -> anyhow::Result<()> {
        let server = app.db.get_server(&request.server_id)?;
        let id = CString::new(request.id.clone())?;
        let userdata = userdata as usize;
        let progress: sftp::ProgressCallback = Box::new(move |done, total| progress_cb(id.as_ptr(), done, total, userdata as *mut c_void));
        crate::sftp_transfer::transfer(&app.db, &server, &request, &control, Some(&progress))
    })();
    app.transfers.finish(&request.id);
    match result {
        Ok(()) => 0,
        Err(error) => {
            let code = match error.downcast_ref::<crate::sftp_transfer::TransferFailure>() {
                Some(crate::sftp_transfer::TransferFailure::Conflict) => -5,
                Some(crate::sftp_transfer::TransferFailure::Cancelled) => -6,
                None => -4,
            };
            if let Ok(message) = CString::new(error.to_string()) { unsafe { *out_error = message.into_raw(); } }
            code
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_download(
    app: *mut OrbitApp,
    server_id: *const c_char,
    remote_path: *const c_char,
    local_path: *const c_char,
    progress_cb: OrbitProgressCallback,
    userdata: *mut std::ffi::c_void,
) -> i32 {
    if app.is_null() || server_id.is_null() || remote_path.is_null() || local_path.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let remote = match unsafe { CStr::from_ptr(remote_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let local = match unsafe { CStr::from_ptr(local_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    let sid_c = CString::new(sid).unwrap_or_default();
    let ud = userdata as usize;
    let cb: sftp::ProgressCallback = Box::new(move |transferred, total| {
        progress_cb(sid_c.as_ptr(), transferred, total, ud as *mut c_void);
    });
    match sftp::SftpManager::download_file(&app.pool, &server, &app.db, remote, local, Some(&cb)) {
        Ok(_) => 0,
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_upload(
    app: *mut OrbitApp,
    server_id: *const c_char,
    local_path: *const c_char,
    remote_path: *const c_char,
    progress_cb: OrbitProgressCallback,
    userdata: *mut std::ffi::c_void,
) -> i32 {
    if app.is_null() || server_id.is_null() || local_path.is_null() || remote_path.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let local = match unsafe { CStr::from_ptr(local_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let remote = match unsafe { CStr::from_ptr(remote_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    let sid_c = CString::new(sid).unwrap_or_default();
    let ud = userdata as usize;
    let cb: sftp::ProgressCallback = Box::new(move |transferred, total| {
        progress_cb(sid_c.as_ptr(), transferred, total, ud as *mut c_void);
    });
    match sftp::SftpManager::upload_file(&app.pool, &server, &app.db, local, remote, Some(&cb)) {
        Ok(_) => 0,
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_upload_dir_packed(
    app: *mut OrbitApp,
    server_id: *const c_char,
    local_dir: *const c_char,
    remote_parent_dir: *const c_char,
    progress_cb: OrbitProgressCallback,
    userdata: *mut c_void,
    out_error: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || local_dir.is_null() || remote_parent_dir.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let local = match unsafe { CStr::from_ptr(local_dir) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let remote_parent = match unsafe { CStr::from_ptr(remote_parent_dir) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    let sid_c = CString::new(sid).unwrap_or_default();
    let ud = userdata as usize;
    let cb: sftp::ProgressCallback = Box::new(move |transferred, total| {
        progress_cb(sid_c.as_ptr(), transferred, total, ud as *mut c_void);
    });
    match sftp::SftpManager::upload_directory_packed(&app.db, &server, local, remote_parent, Some(&cb)) {
        Ok(_) => 0,
        Err(e) => {
            if !out_error.is_null() {
                if let Ok(c_err) = CString::new(e.to_string()) {
                    unsafe { *out_error = c_err.into_raw() };
                }
            }
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_download_dir_packed(
    app: *mut OrbitApp,
    server_id: *const c_char,
    remote_dir: *const c_char,
    local_parent_dir: *const c_char,
    progress_cb: OrbitProgressCallback,
    userdata: *mut c_void,
    out_error: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || remote_dir.is_null() || local_parent_dir.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let remote = match unsafe { CStr::from_ptr(remote_dir) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let local_parent = match unsafe { CStr::from_ptr(local_parent_dir) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    let sid_c = CString::new(sid).unwrap_or_default();
    let ud = userdata as usize;
    let cb: sftp::ProgressCallback = Box::new(move |transferred, total| {
        progress_cb(sid_c.as_ptr(), transferred, total, ud as *mut c_void);
    });
    match sftp::SftpManager::download_directory_packed(&app.db, &server, remote, local_parent, Some(&cb)) {
        Ok(_) => 0,
        Err(e) => {
            if !out_error.is_null() {
                if let Ok(c_err) = CString::new(e.to_string()) {
                    unsafe { *out_error = c_err.into_raw() };
                }
            }
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_read_tail(
    app: *mut OrbitApp,
    server_id: *const c_char,
    remote_path: *const c_char,
    max_bytes: u64,
    out_json: *mut *mut c_char,
    out_error: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || remote_path.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let path = match unsafe { CStr::from_ptr(remote_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    match sftp::SftpManager::read_text_tail(&app.pool, &server, &app.db, path, max_bytes) {
        Ok(doc) => json_to_out(&doc, out_json),
        Err(e) => {
            if !out_error.is_null() {
                if let Ok(c_err) = CString::new(e.to_string()) {
                    unsafe { *out_error = c_err.into_raw() };
                }
            }
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_mkdir(
    app: *mut OrbitApp,
    server_id: *const c_char,
    path: *const c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || path.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let path_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    match sftp::SftpManager::mkdir(&app.pool, &server, &app.db, path_str) {
        Ok(_) => 0,
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_remove(
    app: *mut OrbitApp,
    server_id: *const c_char,
    path: *const c_char,
    is_dir: bool,
) -> i32 {
    if app.is_null() || server_id.is_null() || path.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let path_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    match sftp::SftpManager::remove(&app.pool, &server, &app.db, path_str, is_dir) {
        Ok(_) => 0,
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_disconnect(app: *mut OrbitApp, server_id: *const c_char) -> i32 {
    if app.is_null() || server_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    app.pool.remove(sid);
    0
}

#[no_mangle]
pub extern "C" fn orbit_sftp_read_document(
    app: *mut OrbitApp,
    server_id: *const c_char,
    path: *const c_char,
    max_size: u64,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || path.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let path_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(e) => {
            app.set_error(e.to_string());
            return -3;
        }
    };
    match SftpManager::read_text_document(&app.pool, &server, &app.db, path_str, max_size) {
        Ok(doc) => json_to_out(&doc, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_save_document(
    app: *mut OrbitApp,
    server_id: *const c_char,
    request_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || request_json.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let req = match parse_json_input_with_error::<crate::sftp::SaveRemoteTextRequest>(request_json) {
        Ok(r) => r,
        Err(msg) => {
            app.set_error(msg);
            return -2;
        }
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(e) => {
            app.set_error(e.to_string());
            return -3;
        }
    };
    match SftpManager::save_text_document(&app.pool, &server, &app.db, &req) {
        Ok(outcome) => json_to_out(&outcome, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_read_text_file(
    app: *mut OrbitApp,
    server_id: *const c_char,
    path: *const c_char,
    max_size: u64,
    out_content: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || path.is_null() || out_content.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let path_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    match SftpManager::read_text_file(&app.pool, &server, &app.db, path_str, max_size) {
        Ok(content) => {
            info!(target: "orbit::ffi", server_id = %sid, path = %path_str, content_len = content.len(), "✅ orbit_sftp_read_text_file 成功");
            let c_str = CString::new(&content[..]);
            match c_str {
                Ok(s) => {
                    unsafe { *out_content = s.into_raw() };
                    0
                }
                Err(_) => {
                    error!(target: "orbit::ffi", server_id = %sid, path = %path_str, "CString 转换失败（含 null 字节），已过滤");
                    let sanitized: String = content.chars().filter(|&c| c != '\0').collect();
                    let s = CString::new(sanitized).unwrap_or_default();
                    unsafe { *out_content = s.into_raw() };
                    0
                }
            }
        }
        Err(e) => {
            error!(target: "orbit::ffi", server_id = %sid, path = %path_str, error = %e, "❌ orbit_sftp_read_text_file 失败");
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_write_text_file(
    app: *mut OrbitApp,
    server_id: *const c_char,
    path: *const c_char,
    content: *const c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || path.is_null() || content.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let path_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let content_str = match unsafe { CStr::from_ptr(content) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    info!(target: "orbit::ffi", server_id = %sid, path = %path_str, content_len = content_str.len(), "🔵 orbit_sftp_write_text_file");
    match SftpManager::write_text_file(&app.pool, &server, &app.db, path_str, content_str) {
        Ok(_) => {
            info!(target: "orbit::ffi", server_id = %sid, path = %path_str, "✅ orbit_sftp_write_text_file 成功");
            0
        }
        Err(e) => {
            error!(target: "orbit::ffi", server_id = %sid, path = %path_str, error = %e, "❌ orbit_sftp_write_text_file 失败");
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sftp_rename(
    app: *mut OrbitApp,
    server_id: *const c_char,
    old_path: *const c_char,
    new_path: *const c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || old_path.is_null() || new_path.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let old = match unsafe { CStr::from_ptr(old_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let new = match unsafe { CStr::from_ptr(new_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    info!(target: "orbit::ffi", server_id = %sid, old = %old, new = %new, "🔵 orbit_sftp_rename");
    match SftpManager::rename(&app.pool, &server, &app.db, old, new) {
        Ok(_) => {
            info!(target: "orbit::ffi", server_id = %sid, old = %old, new = %new, "✅ orbit_sftp_rename 成功");
            0
        }
        Err(e) => {
            error!(target: "orbit::ffi", server_id = %sid, old = %old, new = %new, error = %e, "❌ orbit_sftp_rename 失败");
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_get_server_stats(
    app: *mut OrbitApp,
    server_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    match ssh::SshManager::exec_command(&app.pool, &server, &app.db, monitor::get_monitor_script())
    {
        Ok(output) => match monitor::collect_stats(&output) {
            Ok(stats) => json_to_out(&stats, out_json),
            Err(_) => -5,
        },
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_get_server_home(
    app: *mut OrbitApp,
    server_id: *const c_char,
    out_home: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || out_home.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    match ssh::SshManager::exec_command(&app.pool, &server, &app.db, "echo $HOME") {
        Ok(output) => {
            let home = output.trim().to_string();
            let c_home = CString::new(home).unwrap_or_default();
            unsafe { *out_home = c_home.into_raw() };
            0
        }
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_get_server_processes(
    app: *mut OrbitApp,
    server_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    match ssh::SshManager::exec_command(&app.pool, &server, &app.db, monitor::get_process_script())
    {
        Ok(output) => {
            let processes = monitor::parse_processes(&output);
            json_to_out(&processes, out_json)
        }
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_get_server_ports(
    app: *mut OrbitApp,
    server_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    match ssh::SshManager::exec_command(&app.pool, &server, &app.db, monitor::get_ports_script()) {
        Ok(output) => {
            let ports = monitor::parse_listening_ports(&output);
            json_to_out(&ports, out_json)
        }
        Err(_) => -4,
    }
}

#[no_mangle]
pub extern "C" fn orbit_kill_server_process(
    app: *mut OrbitApp,
    server_id: *const c_char,
    pid: u32,
    force: bool,
    out_error: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };
    let cmd = match monitor::build_kill_process_command(pid, force) {
        Ok(cmd) => cmd,
        Err(e) => {
            if !out_error.is_null() {
                if let Ok(c_err) = CString::new(e.to_string()) {
                    unsafe { *out_error = c_err.into_raw() };
                }
            }
            return -5;
        }
    };
    match ssh::SshManager::exec_command_checked(&app.pool, &server, &app.db, &cmd, "终止进程") {
        Ok(_) => 0,
        Err(e) => {
            if !out_error.is_null() {
                if let Ok(c_err) = CString::new(e.to_string()) {
                    unsafe { *out_error = c_err.into_raw() };
                }
            }
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_shutdown_pool(app: *mut OrbitApp) {
    if app.is_null() {
        return;
    }
    let app = unsafe { &*app };
    app.plugins.shutdown_all(Some(&app.tunnels));
    app.tunnels.stop_all();
    let shutdown_work = app.ssh.lock().ok().map(|mut mgr| mgr.take_shutdown_work());
    if let Some(work) = shutdown_work {
        work.finish();
    }
}

/// Updates SSH connection preferences and applies keepalive to live sessions.
#[no_mangle]
pub extern "C" fn orbit_set_connection_settings(
    app: *mut OrbitApp,
    timeout_seconds: u32,
    keepalive_seconds: u32,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let settings = crate::transport::set_connection_settings(timeout_seconds, keepalive_seconds);
    if let Ok(mut manager) = app.ssh.lock() {
        manager.set_keepalive_all(settings.keepalive_seconds);
    }
    app.pool.set_keepalive(settings.keepalive_seconds);
    0
}

#[no_mangle]
pub extern "C" fn orbit_exec_command(
    app: *mut OrbitApp,
    server_id: *const c_char,
    command: *const c_char,
    timeout_ms: u32,
    out_output: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || command.is_null() || out_output.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let cmd = match unsafe { CStr::from_ptr(command) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(s) => s,
        Err(_) => return -3,
    };

    let pool = &app.pool;
    let db = &app.db;
    let _lease = match pool.acquire_scoped(&server, db) {
        Ok(lease) => lease,
        Err(_) => return -4,
    };
    let result = pool.with_session_mut(sid, |session| -> anyhow::Result<String> {
        let mut channel = session.channel_session()?;
        channel.exec(cmd)?;
        let timeout = if timeout_ms > 0 { timeout_ms } else { 30_000 };
        session.set_timeout(timeout);
        let mut output = String::new();
        let read_result = channel.read_to_string(&mut output);
        session.set_timeout(0);
        read_result?;
        Ok(output)
    });

    match result {
        Ok(output) => {
            let c_output = CString::new(output).unwrap_or_default();
            unsafe { *out_output = c_output.into_raw() };
            0
        }
        Err(_) => -5,
    }
}

#[no_mangle]
pub extern "C" fn orbit_preview_ssh_config(
    app: *mut OrbitApp,
    config_path: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let path_opt = if config_path.is_null() {
        None
    } else {
        match unsafe { CStr::from_ptr(config_path) }.to_str() {
            Ok(s) if !s.trim().is_empty() => Some(std::path::PathBuf::from(s)),
            Ok(_) => None,
            Err(_) => return -2,
        }
    };
    match crate::ssh_import::preview_ssh_config(&app.db, path_opt.as_deref()) {
        Ok(preview) => json_to_out(&preview, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_apply_ssh_import(
    app: *mut OrbitApp,
    request_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || request_json.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let req = match parse_json_input_with_error::<crate::ssh_import::SshImportApplyRequest>(request_json) {
        Ok(r) => r,
        Err(msg) => {
            app.set_error(msg);
            return -2;
        }
    };
    match crate::ssh_import::apply_ssh_import(&app.db, &req) {
        Ok(result) => json_to_out(&result, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_preview_xshell_import(
    app: *mut OrbitApp,
    source_path: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let path_opt = if source_path.is_null() {
        None
    } else {
        match unsafe { CStr::from_ptr(source_path) }.to_str() {
            Ok(s) if !s.trim().is_empty() => Some(std::path::PathBuf::from(s)),
            Ok(_) => None,
            Err(_) => return -2,
        }
    };
    match crate::ssh_import::preview_xshell_import(&app.db, path_opt.as_deref()) {
        Ok(preview) => json_to_out(&preview, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_apply_xshell_import(
    app: *mut OrbitApp,
    request_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || request_json.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let req = match parse_json_input_with_error::<crate::ssh_import::SshImportApplyRequest>(request_json) {
        Ok(r) => r,
        Err(msg) => {
            app.set_error(msg);
            return -2;
        }
    };
    match crate::ssh_import::apply_xshell_import(&app.db, &req) {
        Ok(result) => json_to_out(&result, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_redact_text(
    text: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if text.is_null() || out_json.is_null() {
        return -1;
    }
    let input = match unsafe { CStr::from_ptr(text) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let output = crate::redact::redact_text(input);
    json_to_out(&output, out_json)
}

#[no_mangle]
pub extern "C" fn orbit_set_agent_redact_secrets(app: *mut OrbitApp, enabled: bool) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.agent_redact_secrets
        .store(enabled, std::sync::atomic::Ordering::Relaxed);
    0
}

#[no_mangle]
pub extern "C" fn orbit_agent_exec(
    app: *mut OrbitApp,
    server_id: *const c_char,
    command: *const c_char,
    timeout_ms: u32,
    wait_ms: u32,
    max_output_bytes: u32,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || server_id.is_null() || command.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let cmd = match unsafe { CStr::from_ptr(command) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let server = match app.db.get_server(sid) {
        Ok(server) => server,
        Err(_) => return -3,
    };

    let max_bytes = if max_output_bytes == 0 {
        262_144
    } else {
        max_output_bytes as usize
    };

    let redact_secrets = app.agent_redact_secrets.load(std::sync::atomic::Ordering::Relaxed);
    let (job_id, job) = crate::agent::start_agent_job_with_redaction(
        server.clone(),
        app.db_path.clone(),
        cmd.to_string(),
        timeout_ms,
        max_bytes,
        redact_secrets,
    );
    if let Ok(mut jobs) = app.agent_jobs.lock() {
        jobs.insert(job.clone());
    }

    if job.wait_for_finish(wait_ms) {
        let mut result = job.completed_output(&server.id);
        result.job_id = Some(job_id);
        json_to_out(&result, out_json)
    } else {
        let status = job.status_dto();
        let result = crate::agent::AgentExecOutput {
            status: "running".to_string(),
            server_id: server.id.clone(),
            stdout: String::new(),
            stderr: String::new(),
            exit_code: -1,
            duration_ms: status.duration_ms,
            truncated: false,
            stdout_bytes: 0,
            stderr_bytes: 0,
            job_id: Some(job_id),
            mode: "read".to_string(),
            escalated: false,
            redaction_count: status.redaction_count,
        };
        json_to_out(&result, out_json)
    }
}

#[no_mangle]
pub extern "C" fn orbit_agent_job_status(
    app: *mut OrbitApp,
    job_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || job_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let job_id = match unsafe { CStr::from_ptr(job_id) }.to_str() {
        Ok(value) => value,
        Err(_) => return -2,
    };
    let job = match app.agent_jobs.lock() {
        Ok(jobs) => jobs.get(job_id),
        Err(_) => None,
    };
    match job {
        Some(job) => json_to_out(&job.status_dto(), out_json),
        None => -3,
    }
}

#[no_mangle]
pub extern "C" fn orbit_agent_job_output(
    app: *mut OrbitApp,
    job_id: *const c_char,
    cursor: u64,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || job_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let job_id = match unsafe { CStr::from_ptr(job_id) }.to_str() {
        Ok(value) => value,
        Err(_) => return -2,
    };
    let job = match app.agent_jobs.lock() {
        Ok(jobs) => jobs.get(job_id),
        Err(_) => None,
    };
    match job {
        Some(job) => json_to_out(&job.output_dto(cursor as usize), out_json),
        None => -3,
    }
}

#[no_mangle]
pub extern "C" fn orbit_agent_job_cancel(app: *mut OrbitApp, job_id: *const c_char) -> i32 {
    if app.is_null() || job_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let job_id = match unsafe { CStr::from_ptr(job_id) }.to_str() {
        Ok(value) => value,
        Err(_) => return -2,
    };
    let job = match app.agent_jobs.lock() {
        Ok(jobs) => jobs.get(job_id),
        Err(_) => None,
    };
    match job {
        Some(job) => {
            job.cancel();
            0
        }
        None => -3,
    }
}

#[no_mangle]
pub extern "C" fn orbit_sync_export_backup(
    app: *mut OrbitApp,
    path: *const c_char,
    passphrase: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || path.is_null() || passphrase.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let path_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let pass_str = match unsafe { CStr::from_ptr(passphrase) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    match crate::sync::export_encrypted_backup(&app.db, std::path::Path::new(path_str), pass_str) {
        Ok(count) => json_to_out(&serde_json::json!({ "exportedCount": count }), out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sync_import_backup(
    app: *mut OrbitApp,
    path: *const c_char,
    passphrase: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || path.is_null() || passphrase.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let path_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let pass_str = match unsafe { CStr::from_ptr(passphrase) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    match crate::sync::import_encrypted_backup(&app.db, std::path::Path::new(path_str), pass_str) {
        Ok(report) => json_to_out(&report, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sync_prepare_pull(
    app: *mut OrbitApp,
    config_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || config_json.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let cfg = match parse_json_input_with_error::<crate::sync::providers::SyncEndpointConfig>(config_json) {
        Ok(c) => c,
        Err(msg) => {
            app.set_error(msg);
            return -2;
        }
    };
    match crate::sync::prepare_pull_request(&cfg) {
        Ok(spec) => json_to_out(&spec, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_sync_apply_and_prepare_push(
    app: *mut OrbitApp,
    request_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || request_json.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ApplyPullReq {
        config: crate::sync::providers::SyncEndpointConfig,
        passphrase: String,
        remote_status: u16,
        remote_body_b64: String,
        remote_etag: Option<String>,
    }
    let req = match parse_json_input_with_error::<ApplyPullReq>(request_json) {
        Ok(r) => r,
        Err(msg) => {
            app.set_error(msg);
            return -2;
        }
    };
    use base64::Engine as _;
    let body_bytes = match base64::engine::general_purpose::STANDARD.decode(&req.remote_body_b64) {
        Ok(b) => b,
        Err(_) => {
            app.set_error("远端同步包 Base64 解码失败");
            return -2;
        }
    };
    match crate::sync::apply_pulled_and_prepare_push(
        &app.db,
        &req.config,
        &req.passphrase,
        req.remote_status,
        &body_bytes,
        req.remote_etag.as_deref(),
    ) {
        Ok((report, push_spec)) => json_to_out(
            &serde_json::json!({ "report": report, "pushRequest": push_spec }),
            out_json,
        ),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_tunnel_list_rules(
    app: *mut OrbitApp,
    server_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let sid = if server_id.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(server_id) }.to_str().ok()
    };
    match crate::tunnel::TunnelRegistry::list_rules(&app.db, sid) {
        Ok(rules) => json_to_out(&rules, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_tunnel_save_rule(
    app: *mut OrbitApp,
    rule_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || rule_json.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let input = match parse_json_input_with_error::<crate::tunnel::TunnelRuleInput>(rule_json) {
        Ok(v) => v,
        Err(msg) => {
            app.set_error(msg);
            return -2;
        }
    };
    match crate::tunnel::TunnelRegistry::save_rule(&app.db, &input) {
        Ok(rule) => json_to_out(&rule, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_tunnel_delete_rule(app: *mut OrbitApp, rule_id: *const c_char) -> i32 {
    if app.is_null() || rule_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let id = match unsafe { CStr::from_ptr(rule_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    match app.tunnels.delete_rule(&app.db, id) {
        Ok(()) => 0,
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_tunnel_start(
    app: *mut OrbitApp,
    rule_id: *const c_char,
    owner_session: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || rule_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let id = match unsafe { CStr::from_ptr(rule_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let owner = if owner_session.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(owner_session) }
            .to_str()
            .ok()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    match app.tunnels.start_tunnel(&app.db, id, owner) {
        Ok(status) => json_to_out(&status, out_json),
        Err(e) => {
            app.set_error(e.to_string());
            -4
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_tunnel_stop(app: *mut OrbitApp, rule_id: *const c_char) -> i32 {
    if app.is_null() || rule_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let id = match unsafe { CStr::from_ptr(rule_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    app.tunnels.stop_tunnel(id);
    0
}

#[no_mangle]
pub extern "C" fn orbit_tunnel_stop_for_session(app: *mut OrbitApp, owner_session: *const c_char) -> i32 {
    if app.is_null() || owner_session.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let session = match unsafe { CStr::from_ptr(owner_session) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    app.tunnels.stop_tunnels_for_session(session) as i32
}

#[no_mangle]
pub extern "C" fn orbit_tunnel_list_active(app: *mut OrbitApp, out_json: *mut *mut c_char) -> i32 {
    if app.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let active = app.tunnels.list_active();
    json_to_out(&active, out_json)
}

#[no_mangle]
pub extern "C" fn orbit_start_port_forward(
    app: *mut OrbitApp,
    forwarding_id: *const c_char,
    server_id: *const c_char,
    local_port: u16,
    remote_host: *const c_char,
    remote_port: u16,
    out_local_port: *mut u16,
) -> i32 {
    if app.is_null()
        || forwarding_id.is_null()
        || server_id.is_null()
        || remote_host.is_null()
        || out_local_port.is_null()
    {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let fid = match unsafe { CStr::from_ptr(forwarding_id) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            app.set_error(format!("端口转发 ID 不是有效 UTF-8: {}", e));
            return -2;
        }
    };
    let sid = match unsafe { CStr::from_ptr(server_id) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            app.set_error(format!("服务器 ID 不是有效 UTF-8: {}", e));
            return -2;
        }
    };
    let rhost = match unsafe { CStr::from_ptr(remote_host) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            app.set_error(format!("远端地址不是有效 UTF-8: {}", e));
            return -2;
        }
    };
    match crate::service::start_port_forward(app, fid, sid, local_port, rhost, remote_port) {
        Ok(port) => { unsafe { *out_local_port = port }; 0 }
        Err(error) => { app.set_error(error.to_string()); -4 }
    }
}

pub(crate) fn spawn_port_forward_listener<F, K>(
    listener: TcpListener,
    running: Arc<AtomicBool>,
    keep_alive: K,
    on_connection: F,
) -> std::thread::JoinHandle<()>
where
    F: Fn(TcpStream, Arc<AtomicBool>) + Send + Sync + 'static,
    K: Send + 'static,
{
    let on_connection = Arc::new(on_connection);
    std::thread::spawn(move || {
        let _keep_alive = keep_alive;
        while running.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((local_tcp, _)) => {
                    let handler = on_connection.clone();
                    let run = running.clone();
                    std::thread::spawn(move || handler(local_tcp, run));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => {
                    error!(target: "orbit::ffi", error = %e, "端口转发 accept 失败");
                    break;
                }
            }
        }
    })
}

pub(crate) fn open_port_forward_channel(
    session: &ssh2::Session,
    remote_host: &str,
    remote_port: u16,
    running: &Arc<AtomicBool>,
) -> Option<ssh2::Channel> {
    let mut idle_sleep = Duration::from_micros(500);
    const MIN_IDLE_SLEEP: Duration = Duration::from_micros(500);
    const MAX_IDLE_SLEEP: Duration = Duration::from_millis(10);

    while running.load(Ordering::Relaxed) {
        match session.channel_direct_tcpip(remote_host, remote_port, None) {
            Ok(channel) => return Some(channel),
            Err(e) if ssh_error_would_block(&e) => {
                std::thread::sleep(idle_sleep);
                idle_sleep = std::cmp::min(idle_sleep * 2, MAX_IDLE_SLEEP);
            }
            Err(e) => {
                error!(target: "orbit::ffi", error = %e, "端口转发远端通道创建失败");
                return None;
            }
        }
        if idle_sleep < MIN_IDLE_SLEEP {
            idle_sleep = MIN_IDLE_SLEEP;
        }
    }
    None
}

fn ssh_error_would_block(error: &ssh2::Error) -> bool {
    error.code() == ssh2::ErrorCode::Session(-37)
}

pub(crate) fn proxy_port_forward_connection(
    mut local_tcp: TcpStream,
    mut channel: ssh2::Channel,
    running: std::sync::Arc<AtomicBool>,
) {
    local_tcp.set_nonblocking(true).ok();

    let mut buf_up = [0u8; 32768];
    let mut buf_down = [0u8; 32768];
    let mut idle_sleep = Duration::from_micros(500);
    const MIN_IDLE_SLEEP: Duration = Duration::from_micros(500);
    const MAX_IDLE_SLEEP: Duration = Duration::from_millis(10);

    loop {
        if !running.load(Ordering::Relaxed) {
            break;
        }

        let mut did_work = false;

        match channel.read(&mut buf_down) {
            Ok(n) if n > 0 => {
                did_work = true;
                let mut written = 0;
                while written < n {
                    match local_tcp.write(&buf_down[written..n]) {
                        Ok(w) => written += w,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(std::time::Duration::from_micros(500));
                            continue;
                        }
                        Err(_) => return,
                    }
                }
            }
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => break,
        }

        match local_tcp.read(&mut buf_up) {
            Ok(n) if n > 0 => {
                did_work = true;
                let mut written = 0;
                while written < n {
                    match channel.write(&buf_up[written..n]) {
                        Ok(w) => written += w,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(std::time::Duration::from_micros(500));
                            continue;
                        }
                        Err(_) => return,
                    }
                }
            }
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => break,
        }

        if !running.load(Ordering::Relaxed) {
            break;
        }
        if did_work {
            idle_sleep = MIN_IDLE_SLEEP;
        } else {
            std::thread::sleep(idle_sleep);
            idle_sleep = std::cmp::min(idle_sleep * 2, MAX_IDLE_SLEEP);
        }
    }
}

#[cfg(test)]
mod port_forward_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;

    #[test]
    fn listener_accepts_second_connection_while_first_proxy_is_active() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let running = std::sync::Arc::new(AtomicBool::new(true));
        let connection_count = std::sync::Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel();
        let count_for_handler = connection_count.clone();

        let handle =
            spawn_port_forward_listener(listener, running.clone(), (), move |_tcp, run| {
                let index = count_for_handler.fetch_add(1, Ordering::SeqCst) + 1;
                tx.send(index).unwrap();
                while index == 1 && run.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(10));
                }
            });

        let _first = TcpStream::connect(("127.0.0.1", port)).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), 1);

        let _second = TcpStream::connect(("127.0.0.1", port)).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), 2);

        running.store(false, Ordering::Relaxed);
        handle.join().unwrap();
    }
}

#[no_mangle]
pub extern "C" fn orbit_stop_port_forward(app: *mut OrbitApp, forwarding_id: *const c_char) -> i32 {
    if app.is_null() || forwarding_id.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let fid = match unsafe { CStr::from_ptr(forwarding_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let mut mgr = match app.ssh.lock() {
        Ok(m) => m,
        Err(_) => return -3,
    };
    mgr.stop_port_forward(fid);
    0
}

#[no_mangle]
pub extern "C" fn orbit_export_config(app: *mut OrbitApp, out_json: *mut *mut c_char) -> i32 {
    orbit_export_config_with_options(app, false, out_json)
}

#[no_mangle]
pub extern "C" fn orbit_export_config_with_options(
    app: *mut OrbitApp,
    include_secrets: bool,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let servers = match app.db.list_servers() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    let credential_groups = match app.db.list_credential_groups() {
        Ok(cg) => cg,
        Err(_) => return -2,
    };

    let mut servers_val = match serde_json::to_value(&servers) {
        Ok(v) => v,
        Err(_) => return -2,
    };
    let mut groups_val = match serde_json::to_value(&credential_groups) {
        Ok(v) => v,
        Err(_) => return -2,
    };
    if !include_secrets {
        crate::redact::strip_secret_fields(&mut servers_val);
        crate::redact::strip_secret_fields(&mut groups_val);
    }

    let payload = serde_json::json!({
        "servers": servers_val,
        "credential_groups": groups_val,
        "exported_at": chrono::Utc::now().to_rfc3339(),
    });
    json_to_out(&payload, out_json)
}

#[no_mangle]
pub extern "C" fn orbit_import_config(
    app: *mut OrbitApp,
    json_input: *const c_char,
    strategy: i32,
    out_count: *mut i32,
) -> i32 {
    if app.is_null() || json_input.is_null() || out_count.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    let s = match unsafe { CStr::from_ptr(json_input) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };

    #[derive(serde::Deserialize)]
    struct ImportCredentialGroup {
        #[serde(default)]
        id: String,
        name: String,
        #[serde(default = "default_import_auth_type")]
        auth_type: String,
        username: String,
        #[serde(default)]
        password: Option<String>,
        #[serde(default)]
        private_key: Option<String>,
        #[serde(default = "default_import_key_source")]
        key_source: String,
        #[serde(default)]
        key_file_path: String,
        #[serde(default)]
        key_passphrase: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct ImportServer {
        #[serde(default)]
        id: String,
        name: String,
        host: String,
        #[serde(default = "default_import_port")]
        port: u16,
        #[serde(default)]
        group_name: String,
        #[serde(default = "default_import_auth_type")]
        auth_type: String,
        username: String,
        #[serde(default)]
        password: Option<String>,
        #[serde(default)]
        private_key: Option<String>,
        #[serde(default = "default_import_key_source")]
        key_source: String,
        #[serde(default)]
        key_file_path: String,
        #[serde(default)]
        key_passphrase: Option<String>,
        #[serde(default)]
        credential_group_id: String,
        #[serde(default)]
        jump_server_id: String,
        #[serde(default)]
        proxy_type: String,
        #[serde(default)]
        proxy_host: String,
        #[serde(default)]
        proxy_port: u16,
        #[serde(default)]
        proxy_username: String,
        #[serde(default)]
        proxy_password: Option<String>,
        #[serde(default)]
        folder_id: Option<String>,
    }

    fn default_import_auth_type() -> String {
        "password".to_string()
    }
    fn default_import_key_source() -> String {
        "content".to_string()
    }
    fn default_import_port() -> u16 {
        22
    }

    #[derive(serde::Deserialize)]
    struct ImportPayload {
        servers: Option<Vec<ImportServer>>,
        credential_groups: Option<Vec<ImportCredentialGroup>>,
    }

    let payload: ImportPayload = match serde_json::from_str(s) {
        Ok(p) => p,
        Err(_) => return -3,
    };

    let mut imported_count: i32 = 0;

    let mut credential_group_id_map: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    if let Some(groups) = &payload.credential_groups {
        let existing = app.db.list_credential_groups().unwrap_or_default();
        let existing_by_name: std::collections::HashMap<String, CredentialGroup> =
            existing.into_iter().map(|cg| (cg.name.clone(), cg)).collect();

        for cg in groups {
            if let Some(existing_cg) = existing_by_name.get(&cg.name) {
                credential_group_id_map.insert(cg.id.clone(), existing_cg.id.clone());
                if strategy == 1 {
                    let input = CredentialGroupInput {
                        name: cg.name.clone(),
                        auth_type: Some(cg.auth_type.clone()),
                        username: cg.username.clone(),
                        password: cg.password.clone().or_else(|| Some(existing_cg.password.clone())),
                        private_key: cg
                            .private_key
                            .clone()
                            .or_else(|| Some(existing_cg.private_key.clone())),
                        key_source: Some(cg.key_source.clone()),
                        key_file_path: Some(cg.key_file_path.clone()),
                        key_passphrase: cg
                            .key_passphrase
                            .clone()
                            .or_else(|| Some(existing_cg.key_passphrase.clone())),
                    };
                    if let Ok(updated) = app.db.update_credential_group(&existing_cg.id, &input) {
                        credential_group_id_map.insert(cg.id.clone(), updated.id);
                        imported_count += 1;
                    }
                }
            } else {
                let input = CredentialGroupInput {
                    name: cg.name.clone(),
                    auth_type: Some(cg.auth_type.clone()),
                    username: cg.username.clone(),
                    password: cg.password.clone(),
                    private_key: cg.private_key.clone(),
                    key_source: Some(cg.key_source.clone()),
                    key_file_path: Some(cg.key_file_path.clone()),
                    key_passphrase: cg.key_passphrase.clone(),
                };
                if let Ok(added) = app.db.add_credential_group(&input) {
                    credential_group_id_map.insert(cg.id.clone(), added.id);
                    imported_count += 1;
                }
            }
        }
    }

    let mut server_id_map: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    if let Some(srvs) = &payload.servers {
        let existing = app.db.list_servers().unwrap_or_default();
        let existing_by_host: std::collections::HashMap<String, String> = existing
            .into_iter()
            .map(|s| (format!("{}:{}", s.host, s.port), s.id))
            .collect();

        for server in srvs {
            let host_key = format!("{}:{}", server.host, server.port);
            if let Some(existing_id) = existing_by_host.get(&host_key) {
                server_id_map.insert(server.id.clone(), existing_id.clone());
            }
        }

        for server in srvs {
            let host_key = format!("{}:{}", server.host, server.port);
            let credential_group_id = credential_group_id_map
                .get(&server.credential_group_id)
                .cloned()
                .unwrap_or_else(|| server.credential_group_id.clone());
            let jump_server_id = server_id_map
                .get(&server.jump_server_id)
                .cloned()
                .unwrap_or_else(|| server.jump_server_id.clone());
            let input = ServerInput {
                name: server.name.clone(),
                host: server.host.clone(),
                port: Some(server.port),
                group_name: Some(server.group_name.clone()),
                auth_type: Some(server.auth_type.clone()),
                username: server.username.clone(),
                password: server.password.clone(),
                private_key: server.private_key.clone(),
                key_source: Some(server.key_source.clone()),
                key_file_path: Some(server.key_file_path.clone()),
                key_passphrase: server.key_passphrase.clone(),
                credential_group_id: Some(credential_group_id),
                jump_server_id: Some(jump_server_id),
                proxy_type: Some(server.proxy_type.clone()),
                proxy_host: Some(server.proxy_host.clone()),
                proxy_port: Some(server.proxy_port),
                proxy_username: Some(server.proxy_username.clone()),
                proxy_password: server.proxy_password.clone(),
                folder_id: server.folder_id.clone(),
            };

            if let Some(existing_id) = existing_by_host.get(&host_key) {
                if strategy == 1 {
                    if let Ok(updated) = app.db.update_server(existing_id, &input) {
                        server_id_map.insert(server.id.clone(), updated.id);
                        imported_count += 1;
                    }
                }
            } else if let Ok(added) = app.db.add_server(&input) {
                server_id_map.insert(server.id.clone(), added.id);
                imported_count += 1;
            }
        }
    }

    unsafe { *out_count = imported_count };
    0
}

fn write_json_out<T: serde::Serialize>(out_json: *mut *mut c_char, value: &T) -> i32 {
    match serde_json::to_string(value).ok().and_then(|s| CString::new(s).ok()) {
        Some(cstr) => {
            unsafe { *out_json = cstr.into_raw() };
            0
        }
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_list(
    app: *mut OrbitApp,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    match app.plugins.list_catalog(&app.db) {
        Ok(catalog) => write_json_out(out_json, &catalog),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_set_state(
    app: *mut OrbitApp,
    plugin_id: *const c_char,
    enabled: bool,
    pinned: bool,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || plugin_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(pid) = cstr_to_str(plugin_id, "plugin_id") else {
        app.set_error("无效的 plugin_id");
        return -1;
    };
    match app.plugins.set_state(&app.db, pid, enabled, pinned, Some(&app.tunnels)) {
        Ok(catalog) => write_json_out(out_json, &catalog),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_save_config(
    app: *mut OrbitApp,
    plugin_id: *const c_char,
    config_json: *const c_char,
    secrets_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || plugin_id.is_null() || config_json.is_null() || secrets_json.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(pid) = cstr_to_str(plugin_id, "plugin_id") else {
        app.set_error("无效的 plugin_id");
        return -1;
    };
    let config: serde_json::Value = match parse_json_input_with_error(config_json) {
        Ok(v) => v,
        Err(e) => {
            app.set_error(e);
            return -1;
        }
    };
    let secrets: std::collections::HashMap<String, String> = match parse_json_input_with_error(secrets_json) {
        Ok(v) => v,
        Err(e) => {
            app.set_error(e);
            return -1;
        }
    };
    match app.plugins.save_config(&app.db, pid, &config, &secrets) {
        Ok(catalog) => write_json_out(out_json, &catalog),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_uninstall(
    app: *mut OrbitApp,
    plugin_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || plugin_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(pid) = cstr_to_str(plugin_id, "plugin_id") else {
        app.set_error("无效的 plugin_id");
        return -1;
    };
    match app.plugins.uninstall(&app.db, pid, Some(&app.tunnels)) {
        Ok(catalog) => write_json_out(out_json, &catalog),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_call(
    app: *mut OrbitApp,
    plugin_id: *const c_char,
    method: *const c_char,
    params_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || plugin_id.is_null() || method.is_null() || params_json.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(pid) = cstr_to_str(plugin_id, "plugin_id") else {
        app.set_error("无效的 plugin_id");
        return -1;
    };
    let Ok(m) = cstr_to_str(method, "method") else {
        app.set_error("无效的 method");
        return -1;
    };
    let params: serde_json::Value = match parse_json_input_with_error(params_json) {
        Ok(v) => v,
        Err(e) => {
            app.set_error(e);
            return -1;
        }
    };
    let redact = app.agent_redact_secrets.load(std::sync::atomic::Ordering::Relaxed);
    match app.plugins.call_plugin_with_tunnels(&app.db, &app.pool, Some(&app.tunnels), redact, pid, m, params) {
        Ok(outcome) => write_json_out(out_json, &outcome),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_sync_inventory(
    app: *mut OrbitApp,
    plugin_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || plugin_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(pid) = cstr_to_str(plugin_id, "plugin_id") else {
        app.set_error("无效的 plugin_id");
        return -1;
    };
    let redact = app.agent_redact_secrets.load(std::sync::atomic::Ordering::Relaxed);
    match app.plugins.sync_inventory(&app.db, &app.pool, redact, pid) {
        Ok(summary) => write_json_out(out_json, &summary),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_logs(
    app: *mut OrbitApp,
    plugin_id: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || plugin_id.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(pid) = cstr_to_str(plugin_id, "plugin_id") else {
        app.set_error("无效的 plugin_id");
        return -1;
    };
    let logs = app.plugins.get_logs(pid);
    write_json_out(out_json, &logs)
}

#[no_mangle]
pub extern "C" fn orbit_plugins_fetch_registry(
    app: *mut OrbitApp,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    match app.plugins.fetch_registry(&app.db) {
        Ok(reg) => write_json_out(out_json, &reg),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_install_remote(
    app: *mut OrbitApp,
    url: *const c_char,
    sha256: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || url.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(u) = cstr_to_str(url, "url") else {
        app.set_error("无效的 url");
        return -1;
    };
    let expected_sha = if sha256.is_null() {
        None
    } else {
        cstr_to_str(sha256, "sha256").ok().filter(|s| !s.trim().is_empty())
    };
    match app.plugins.install_from_url(&app.db, u, expected_sha) {
        Ok(catalog) => write_json_out(out_json, &catalog),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_install_local(
    app: *mut OrbitApp,
    path: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || path.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(p) = cstr_to_str(path, "path") else {
        app.set_error("无效的 path");
        return -1;
    };
    match app.plugins.install_from_local(&app.db, p) {
        Ok(catalog) => write_json_out(out_json, &catalog),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_add_registry(
    app: *mut OrbitApp,
    name: *const c_char,
    url: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || name.is_null() || url.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(n) = cstr_to_str(name, "name") else {
        app.set_error("无效的 name");
        return -1;
    };
    let Ok(u) = cstr_to_str(url, "url") else {
        app.set_error("无效的 url");
        return -1;
    };
    match app.plugins.add_registry_source(&app.db, n, u) {
        Ok(sources) => write_json_out(out_json, &sources),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_remove_registry(
    app: *mut OrbitApp,
    url: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || url.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(u) = cstr_to_str(url, "url") else {
        app.set_error("无效的 url");
        return -1;
    };
    match app.plugins.remove_registry_source(&app.db, u) {
        Ok(sources) => write_json_out(out_json, &sources),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_plugins_agent_request(
    app: *mut OrbitApp,
    action: *const c_char,
    args_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if app.is_null() || action.is_null() || args_json.is_null() || out_json.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    let Ok(act) = cstr_to_str(action, "action") else {
        app.set_error("无效的 action");
        return -1;
    };
    let args: serde_json::Value = match parse_json_input_with_error(args_json) {
        Ok(v) => v,
        Err(e) => {
            app.set_error(e);
            return -1;
        }
    };
    let redact = app.agent_redact_secrets.load(std::sync::atomic::Ordering::Relaxed);
    match app.plugins.handle_agent_request(&app.db, &app.pool, redact, act, args) {
        Ok(val) => write_json_out(out_json, &val),
        Err(err) => {
            app.set_error(err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn orbit_free_string(s: *mut c_char) {
    if !s.is_null() {
        unsafe { drop(CString::from_raw(s)) };
    }
}

fn parse_json_input<T: serde::de::DeserializeOwned>(json: *const c_char) -> Result<T, ()> {
    let s = unsafe { CStr::from_ptr(json) }.to_str().map_err(|_| ())?;
    serde_json::from_str(s).map_err(|_| ())
}

fn parse_json_input_with_error<T: serde::de::DeserializeOwned>(
    json: *const c_char,
) -> Result<T, String> {
    let s = unsafe { CStr::from_ptr(json) }
        .to_str()
        .map_err(|e| format!("输入不是有效 UTF-8: {}", e))?;
    serde_json::from_str(s).map_err(|e| e.to_string())
}

fn cstr_to_str<'a>(value: *const c_char, label: &str) -> anyhow::Result<&'a str> {
    if value.is_null() {
        return Err(anyhow::anyhow!("{} 为空", label));
    }
    unsafe { CStr::from_ptr(value) }
        .to_str()
        .map_err(|e| anyhow::anyhow!("{} 不是有效 UTF-8: {}", label, e))
}

fn database_json_operation<T: serde::Serialize>(
    app: *mut OrbitApp,
    out_json: *mut *mut c_char,
    operation: impl FnOnce(&OrbitApp) -> anyhow::Result<T>,
) -> i32 {
    if app.is_null() {
        return -1;
    }
    let app = unsafe { &*app };
    app.clear_error();
    if out_json.is_null() {
        app.set_error("数据库操作输出指针为空");
        return -1;
    }

    match operation(app) {
        Ok(value) => {
            let code = json_to_out(&value, out_json);
            if code != 0 {
                app.set_error("序列化数据库操作结果失败");
            }
            code
        }
        Err(e) => {
            app.set_error(format!("数据库操作失败: {}", e));
            -2
        }
    }
}

fn server_organization_json_result<T: serde::Serialize>(
    app: &OrbitApp,
    out_json: *mut *mut c_char,
    action: &str,
    result: anyhow::Result<T>,
) -> i32 {
    match result {
        Ok(value) => {
            let code = json_to_out(&value, out_json);
            if code != 0 {
                app.set_error(format!("序列化{}结果失败", action));
            }
            code
        }
        Err(error) => {
            app.set_error(format!("{}失败: {}", action, error));
            -3
        }
    }
}

fn server_organization_status_result(
    app: &OrbitApp,
    action: &str,
    result: anyhow::Result<()>,
) -> i32 {
    match result {
        Ok(()) => 0,
        Err(error) => {
            app.set_error(format!("{}失败: {}", action, error));
            -3
        }
    }
}

fn json_to_out<T: serde::Serialize>(value: &T, out: *mut *mut c_char) -> i32 {
    match serde_json::to_string(value) {
        Ok(json) => {
            let c_str = CString::new(json).unwrap_or_default();
            unsafe { *out = c_str.into_raw() };
            0
        }
        Err(_) => -99,
    }
}

#[cfg(test)]
mod export_import_ffi_tests {
    use super::*;

    #[test]
    fn export_defaults_to_stripping_secrets_and_opt_in_includes_them() {
        let db_path = CString::new(":memory:").unwrap();
        let app = orbit_app_new(db_path.as_ptr());
        assert!(!app.is_null());

        let server_json = CString::new(
            r#"{"name":"srv-a","host":"192.0.2.30","port":22,"username":"ops","password":"pw-a","private_key":"pk-a","key_passphrase":"pp-a","proxy_password":"proxy-a"}"#,
        )
        .unwrap();
        let mut created_out: *mut c_char = ptr::null_mut();
        assert_eq!(orbit_add_server(app, server_json.as_ptr(), &mut created_out), 0);
        orbit_free_string(created_out);

        let cg_json = CString::new(
            r#"{"name":"cg-a","username":"ops","password":"cg-pw","private_key":"cg-pk","key_passphrase":"cg-pp"}"#,
        )
        .unwrap();
        let mut cg_out: *mut c_char = ptr::null_mut();
        assert_eq!(orbit_add_credential_group(app, cg_json.as_ptr(), &mut cg_out), 0);
        orbit_free_string(cg_out);

        let mut stripped_ptr: *mut c_char = ptr::null_mut();
        assert_eq!(orbit_export_config(app, &mut stripped_ptr), 0);
        let stripped = unsafe { CStr::from_ptr(stripped_ptr) }.to_str().unwrap().to_string();
        orbit_free_string(stripped_ptr);
        for secret in ["pw-a", "pk-a", "pp-a", "proxy-a", "cg-pw", "cg-pk", "cg-pp"] {
            assert!(!stripped.contains(secret), "default FFI export leaked `{secret}`");
        }

        let mut full_ptr: *mut c_char = ptr::null_mut();
        assert_eq!(orbit_export_config_with_options(app, true, &mut full_ptr), 0);
        let full = unsafe { CStr::from_ptr(full_ptr) }.to_str().unwrap().to_string();
        orbit_free_string(full_ptr);
        for secret in ["pw-a", "pk-a", "pp-a", "proxy-a", "cg-pw", "cg-pk", "cg-pp"] {
            assert!(full.contains(secret), "opt-in FFI export missing `{secret}`");
        }

        // Re-importing secret-stripped JSON with overwrite strategy preserves existing secrets
        let stripped_c = CString::new(stripped).unwrap();
        let mut count: i32 = 0;
        assert_eq!(orbit_import_config(app, stripped_c.as_ptr(), 1, &mut count), 0);
        assert_eq!(count, 2);

        let app_ref = unsafe { &*app };
        let reloaded_srv = &app_ref.db.list_servers().unwrap()[0];
        assert_eq!(reloaded_srv.password, "pw-a");
        assert_eq!(reloaded_srv.proxy_password, "proxy-a");
        let reloaded_cg = &app_ref.db.list_credential_groups().unwrap()[0];
        assert_eq!(reloaded_cg.password, "cg-pw");

        orbit_app_free(app);
    }
}

#[cfg(test)]
mod real_server_ffi_tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    extern "C" fn collect_data(
        _session_id: *const c_char,
        data: *const u8,
        data_len: usize,
        userdata: *mut c_void,
    ) {
        if data.is_null() || userdata.is_null() {
            return;
        }
        let buffer = unsafe { &*(userdata as *const Mutex<Vec<u8>>) };
        let bytes = unsafe { std::slice::from_raw_parts(data, data_len) };
        buffer.lock().unwrap().extend_from_slice(bytes);
    }

    extern "C" fn ignore_closed(_session_id: *const c_char, _userdata: *mut c_void) {}

    fn last_error(app: *mut OrbitApp) -> String {
        let mut out: *mut c_char = ptr::null_mut();
        if orbit_get_last_error(app, &mut out) != 0 || out.is_null() {
            return String::new();
        }
        let message = unsafe { CStr::from_ptr(out).to_string_lossy().into_owned() };
        orbit_free_string(out);
        message
    }

    fn wait_until(buffer: &Mutex<Vec<u8>>, timeout: Duration, condition: impl Fn(&str) -> bool) -> bool {
        let started = Instant::now();
        while started.elapsed() < timeout {
            let text = String::from_utf8_lossy(&buffer.lock().unwrap()).into_owned();
            if condition(&text) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn server_input(host: &str, user: &str, password: &str) -> ServerInput {
        ServerInput {
            name: "real-server".into(),
            host: host.into(),
            port: Some(22),
            group_name: None,
            auth_type: Some("password".into()),
            username: user.into(),
            password: Some(password.into()),
            private_key: None,
            key_source: None,
            key_file_path: None,
            key_passphrase: None,
            credential_group_id: None,
            jump_server_id: None,
            folder_id: None,
            ..Default::default()
        }
    }

    #[test]
    #[ignore]
    fn real_server_terminal_and_promotion_ffi() {
        let host = std::env::var("ORBIT_TEST_HOST").expect("ORBIT_TEST_HOST");
        let user = std::env::var("ORBIT_TEST_USER").expect("ORBIT_TEST_USER");
        let password = std::env::var("ORBIT_TEST_PASSWORD").expect("ORBIT_TEST_PASSWORD");

        let app = Box::into_raw(Box::new(OrbitApp::new(":memory:").unwrap()));
        let buffer = Box::into_raw(Box::new(Mutex::new(Vec::new())));
        let userdata = buffer as *mut c_void;

        let saved = unsafe { &*app }
            .db
            .add_server(&server_input(&host, &user, &password))
            .unwrap();
        let saved_id = CString::new(saved.id.clone()).unwrap();
        let mut session_out: *mut c_char = ptr::null_mut();
        let rc = orbit_connect_ssh(
            app,
            saved_id.as_ptr(),
            collect_data,
            ignore_closed,
            userdata,
            &mut session_out,
        );
        assert_eq!(rc, 0, "connect failed: {}", last_error(app));
        assert!(!session_out.is_null());
        let session_id = unsafe { CStr::from_ptr(session_out).to_string_lossy().into_owned() };
        assert!(
            wait_until(unsafe { &*buffer }, Duration::from_secs(10), |text| !text.is_empty()),
            "terminal produced no output"
        );

        let connected = unsafe { &*app }.db.get_server(&saved.id).unwrap();
        assert_eq!(connected.last_connection_result.as_deref(), Some("success"));
        assert!(connected.last_connected_at.is_some());

        let command = CString::new("echo $((40+2))\r").unwrap();
        let session_id_c = CString::new(session_id.clone()).unwrap();
        let write_rc = orbit_write_ssh(
            app,
            session_id_c.as_ptr(),
            command.as_ptr() as *const u8,
            command.as_bytes().len(),
        );
        assert_eq!(write_rc, 0, "write failed: {}", last_error(app));
        assert!(
            wait_until(unsafe { &*buffer }, Duration::from_secs(10), |text| {
                text.contains("42")
            }),
            "terminal did not execute command"
        );

        orbit_disconnect_ssh(app, session_id_c.as_ptr());
        orbit_free_string(session_out);

        let temporary_input = TemporaryConnectionInput {
            host: host.clone(),
            port: 22,
            username: user.clone(),
            auth_type: "password".into(),
            password: Some(password.clone()),
            private_key: None,
            key_source: None,
            key_file_path: None,
            key_passphrase: None,
            credential_group_id: None,
            jump_server_id: None,
        };
        let temporary_json = serde_json::to_string(&temporary_input).unwrap();
        let temporary_json_c = CString::new(temporary_json).unwrap();
        let mut temporary_out: *mut c_char = ptr::null_mut();
        let rc = orbit_connect_ssh_temporary(
            app,
            temporary_json_c.as_ptr(),
            collect_data,
            ignore_closed,
            userdata,
            &mut temporary_out,
        );
        assert_eq!(rc, 0, "temporary connect failed: {}", last_error(app));
        let temporary_session =
            unsafe { CStr::from_ptr(temporary_out).to_string_lossy().into_owned() };
        assert!(wait_until(unsafe { &*buffer }, Duration::from_secs(10), |text| {
            !text.is_empty()
        }));

        let promotion = PromoteTemporaryServerInput {
            connection: temporary_input,
            name: "Real Promoted".into(),
            folder_id: None,
            tag_ids: Vec::new(),
        };
        let promotion_json = CString::new(serde_json::to_string(&promotion).unwrap()).unwrap();
        let temporary_session_c = CString::new(temporary_session.clone()).unwrap();
        let mut promoted_out: *mut c_char = ptr::null_mut();
        let rc = orbit_promote_temporary_server(
            app,
            temporary_session_c.as_ptr(),
            promotion_json.as_ptr(),
            &mut promoted_out,
        );
        assert_eq!(rc, 0, "promotion failed: {}", last_error(app));
        let promoted_json = unsafe { CStr::from_ptr(promoted_out).to_string_lossy().into_owned() };
        orbit_free_string(promoted_out);
        let promoted: crate::models::Server = serde_json::from_str(&promoted_json).unwrap();
        assert_eq!(promoted.name, "Real Promoted");
        let stored = unsafe { &*app }.db.get_server(&promoted.id).unwrap();
        assert_eq!(stored.password, password);
        assert_eq!(stored.last_connection_result.as_deref(), Some("success"));

        orbit_disconnect_ssh(app, temporary_session_c.as_ptr());
        orbit_free_string(temporary_out);

        let bad = unsafe { &*app }
            .db
            .add_server(&server_input(&host, &user, "ORBIT_WRONG_PASSWORD"))
            .unwrap();
        let bad_id = CString::new(bad.id.clone()).unwrap();
        let mut bad_session: *mut c_char = ptr::null_mut();
        let rc = orbit_connect_ssh(
            app,
            bad_id.as_ptr(),
            collect_data,
            ignore_closed,
            userdata,
            &mut bad_session,
        );
        assert_ne!(rc, 0, "wrong password unexpectedly connected");
        let error = last_error(app);
        assert!(!error.contains("ORBIT_WRONG_PASSWORD"), "secret leaked: {error}");
        let failed = unsafe { &*app }.db.get_server(&bad.id).unwrap();
        assert_eq!(failed.last_connection_result.as_deref(), Some("failed"));
        assert!(failed.last_attempted_at.is_some());
        assert!(failed
            .last_connection_error
            .as_deref()
            .is_some_and(|message| !message.contains("ORBIT_WRONG_PASSWORD")));

        orbit_app_free(app);
        unsafe { drop(Box::from_raw(buffer)) };
        println!("real server FFI smoke test passed");
    }

    #[test]
    #[ignore]
    fn agent_exec_captures_stdout_stderr_and_exit_code() {
        let host = std::env::var("ORBIT_TEST_HOST").expect("ORBIT_TEST_HOST");
        let user = std::env::var("ORBIT_TEST_USER").expect("ORBIT_TEST_USER");
        let password = std::env::var("ORBIT_TEST_PASSWORD").expect("ORBIT_TEST_PASSWORD");

        let app = Box::into_raw(Box::new(OrbitApp::new(":memory:").unwrap()));
        let saved = unsafe { &*app }
            .db
            .add_server(&server_input(&host, &user, &password))
            .unwrap();
        let sid = CString::new(saved.id).unwrap();
        let cmd = CString::new("printf out; printf err >&2; exit 7").unwrap();
        let mut out: *mut c_char = ptr::null_mut();

        let rc = orbit_agent_exec(app, sid.as_ptr(), cmd.as_ptr(), 10_000, 10_000, 1_048_576, &mut out);
        assert_eq!(rc, 0);
        assert!(!out.is_null());
        let json = unsafe { CStr::from_ptr(out).to_string_lossy().into_owned() };
        assert!(json.contains("\"stdout\":\"out\""), "{json}");
        assert!(json.contains("\"stderr\":\"err\""), "{json}");
        assert!(json.contains("\"exitCode\":7"), "{json}");

        orbit_free_string(out);
        orbit_app_free(app);
    }

    #[test]
    #[ignore]
    fn agent_job_runs_in_background_and_can_be_polled() {
        let host = std::env::var("ORBIT_TEST_HOST").expect("ORBIT_TEST_HOST");
        let user = std::env::var("ORBIT_TEST_USER").expect("ORBIT_TEST_USER");
        let password = std::env::var("ORBIT_TEST_PASSWORD").expect("ORBIT_TEST_PASSWORD");

        let app = Box::into_raw(Box::new(OrbitApp::new(":memory:").unwrap()));
        let saved = unsafe { &*app }
            .db
            .add_server(&server_input(&host, &user, &password))
            .unwrap();
        let sid = CString::new(saved.id).unwrap();
        let cmd = CString::new("sleep 2; echo done").unwrap();
        let mut out: *mut c_char = ptr::null_mut();
        let rc = orbit_agent_exec(app, sid.as_ptr(), cmd.as_ptr(), 30_000, 100, 1_048_576, &mut out);
        assert_eq!(rc, 0);
        let first = unsafe { CStr::from_ptr(out).to_string_lossy().into_owned() };
        orbit_free_string(out);
        assert!(first.contains("\"status\":\"running\""), "{first}");
        let value: serde_json::Value = serde_json::from_str(&first).unwrap();
        let job_id = value["jobId"].as_str().unwrap().to_string();
        let job_c = CString::new(job_id.clone()).unwrap();

        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let mut status_out: *mut c_char = ptr::null_mut();
            let rc = orbit_agent_job_status(app, job_c.as_ptr(), &mut status_out);
            assert_eq!(rc, 0);
            let status = unsafe { CStr::from_ptr(status_out).to_string_lossy().into_owned() };
            orbit_free_string(status_out);
            if status.contains("\"status\":\"completed\"") {
                break;
            }
            assert!(Instant::now() < deadline, "job did not complete: {status}");
            std::thread::sleep(Duration::from_millis(50));
        }

        let mut output_out: *mut c_char = ptr::null_mut();
        let rc = orbit_agent_job_output(app, job_c.as_ptr(), 0, &mut output_out);
        assert_eq!(rc, 0);
        let output = unsafe { CStr::from_ptr(output_out).to_string_lossy().into_owned() };
        orbit_free_string(output_out);
        assert!(output.contains("done"), "{output}");
        orbit_app_free(app);
    }
}
