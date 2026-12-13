// DBPF package writer, ported from dbpf_writer_lib.py.
// The majority of the original code was written by p182
// (https://github.com/p182) for use in this project.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const DBPF_SIGNATURE: &[u8; 4] = b"DBPF";
const DBPF_MAJOR_VERSION: u32 = 2;
const DBPF_MINOR_VERSION: u32 = 0;
const DBPF_USER_MAJOR_VERSION: u32 = 1;
const DBPF_USER_MINOR_VERSION: u32 = 1;
const DBPF_INDEX_MAJOR_VERSION: u32 = 1;
const DBPF_INDEX_MINOR_VERSION: u32 = 3; // typically 3 for DBPF 2.0
const RESOURCE_ALIGNMENT: usize = 16;
const NAME_MAP_TYPE_ID: u32 = 0x0166038C; // _KEY resource name map

/// Run `work` over every item on a pool of worker threads fed by a
/// shared queue. Results keep input order.
fn parallel_map<T, R, F>(items: &[T], work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    if items.is_empty() {
        return Vec::new();
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(items.len());
    if threads <= 1 {
        return items.iter().map(&work).collect();
    }
    let next = AtomicUsize::new(0);
    let partials: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= items.len() {
                            break;
                        }
                        done.push((index, work(&items[index])));
                    }
                    done
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut results: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    for partial in partials {
        for (index, value) in partial {
            results[index] = Some(value);
        }
    }
    results.into_iter().map(|r| r.unwrap()).collect()
}

pub struct Resource {
    pub type_id: u32,
    pub group_id: u32,
    pub instance_id: u64,
    pub data: Vec<u8>,
    pub name: String,
}

/// Derive the resource name stored in the _KEY name map from a source
/// filename: strip the S3_<type>_<group>_<instance>_ prefix and the
/// %%+TAG.ext suffix (e.g. ATLAS_Build_00), matching the naming style
/// of existing UI packages.
fn derive_resource_name(filename: &str) -> Option<String> {
    let base = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let rest = if parse_resource_name(base).is_some() && base.len() > 38 {
        &base[38..]
    } else {
        base
    };
    let name = match rest.find("%%") {
        Some(idx) => &rest[..idx],
        None => match rest.rfind('.') {
            Some(idx) if idx > 0 => &rest[..idx],
            _ => rest,
        },
    };
    let name = name.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Build the _KEY name map resource (type 0x0166038C, group 0,
/// instance 0): u32 version 1, u32 count, then per entry a u64
/// instance, u32 name length and the name bytes. Duplicate instances
/// keep the first name; empty names are skipped.
fn build_name_map(resources: &[Resource], log: &mut dyn FnMut(&str)) -> Option<Resource> {
    if resources.iter().any(|r| r.type_id == NAME_MAP_TYPE_ID) {
        log("  Name map already present; keeping the existing _KEY resource.");
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut entries: Vec<(u64, String)> = Vec::new();
    let mut duplicates = 0usize;
    for res in resources {
        let Some(name) = derive_resource_name(&res.name) else {
            continue;
        };
        if !seen.insert(res.instance_id) {
            duplicates += 1;
            continue;
        }
        entries.push((res.instance_id, name));
    }
    if entries.is_empty() {
        return None;
    }
    if duplicates > 0 {
        log(&format!(
            "  Name map: {duplicates} duplicate instance(s) skipped (first name kept)."
        ));
    }
    log(&format!("  Name map: {} resource name(s).", entries.len()));
    let mut data = Vec::with_capacity(8 + entries.iter().map(|(_, n)| 12 + n.len()).sum::<usize>());
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (instance_id, name) in &entries {
        data.extend_from_slice(&instance_id.to_le_bytes());
        data.extend_from_slice(&(name.len() as u32).to_le_bytes());
        data.extend_from_slice(name.as_bytes());
    }
    Some(Resource {
        type_id: NAME_MAP_TYPE_ID,
        group_id: 0,
        instance_id: 0,
        data,
        name: "_KEY".to_string(),
    })
}

fn bytes_to_human_readable(num_bytes: usize) -> String {
    if num_bytes < 1024 {
        format!("{num_bytes} B")
    } else if num_bytes < 1024 * 1024 {
        format!("{:.2} KB", num_bytes as f64 / 1024.0)
    } else if num_bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", num_bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", num_bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

struct IndexEntry {
    type_id: u32,
    group_id: u32,
    instance_id: u64,
    chunk_offset: u32,
    disk_size: u32,
    mem_size: u32,
    is_compressed_flag: u16,
    unknown_word: u16,
}

pub fn create_dbpf_package(
    output_path: &Path,
    resources: &[Resource],
    log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    log(&format!(
        "--- Starting DBPF package creation: {} ---",
        output_path.display()
    ));

    // The _KEY name map goes first, like in existing UI packages.
    let name_map = build_name_map(resources, log);
    let all_resources: Vec<&Resource> = name_map
        .iter()
        .chain(resources.iter())
        .collect();

    let mut all_data_blocks: Vec<u8> =
        Vec::with_capacity(all_resources.iter().map(|r| r.data.len()).sum());
    let mut index_entries: Vec<IndexEntry> = Vec::new();
    let mut compressed_count = 0usize;
    let mut current_offset: u32 = 96; // data starts after the 96-byte header

    // Compress every resource in parallel, largest first so the big
    // atlases do not land at the tail; assembly below stays in the
    // original order, so the package bytes are unchanged.
    let mut order: Vec<usize> = (0..all_resources.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(all_resources[i].data.len()));
    let compressed_by_order = parallel_map(&order, |&i| {
        let data = &all_resources[i].data;
        if data.is_empty() {
            None
        } else {
            crate::refpack::compress(data)
                .filter(|compressed| compressed.len() < data.len())
        }
    });
    let mut compressed: Vec<Option<Vec<u8>>> =
        (0..all_resources.len()).map(|_| None).collect();
    for (i, value) in order.into_iter().zip(compressed_by_order) {
        compressed[i] = value;
    }
    let mut compressed = compressed.into_iter();

    for (i, res) in all_resources.iter().enumerate() {
        let resource_name = if res.name.is_empty() {
            format!(
                "Resource {} (Type:0x{:X}, Group:0x{:X}, Instance:0x{:X})",
                i + 1,
                res.type_id,
                res.group_id,
                res.instance_id
            )
        } else {
            res.name.clone()
        };
        let original_len = res.data.len();
        let precompressed = compressed.next().flatten();
        // Borrow the resource data unless compression replaces it;
        // avoids cloning every resource (and padding copies it again).
        let mut data_to_process: std::borrow::Cow<[u8]> =
            std::borrow::Cow::Borrowed(&res.data);
        let mut disk_size = original_len;
        let mut is_compressed_flag: u16 = 0x0000;
        let mut mem_size = original_len;

        if res.data.is_empty() {
            log(&format!(
                "  Warning: {resource_name} has empty data. Skipping compression and writing 0-byte resource."
            ));
            data_to_process = std::borrow::Cow::Borrowed(&[]);
            disk_size = 0;
            mem_size = 0;
        } else if let Some(compressed) = precompressed {
            // Built-in RefPack compression; only stored when smaller.
            disk_size = compressed.len();
            data_to_process = std::borrow::Cow::Owned(compressed);
            is_compressed_flag = 0xFFFF;
            compressed_count += 1;
        }

        let padding =
            (RESOURCE_ALIGNMENT - (data_to_process.len() % RESOURCE_ALIGNMENT))
                % RESOURCE_ALIGNMENT;
        let padded_len = data_to_process.len() + padding;
        all_data_blocks.extend_from_slice(&data_to_process);
        all_data_blocks.resize(all_data_blocks.len() + padding, 0);
        index_entries.push(IndexEntry {
            type_id: res.type_id,
            group_id: res.group_id,
            instance_id: res.instance_id,
            chunk_offset: current_offset,
            disk_size: disk_size as u32,
            mem_size: mem_size as u32,
            is_compressed_flag,
            unknown_word: 0x0000,
        });
        current_offset += padded_len as u32;
    }

    log(&format!(
        "\nCompressed {compressed_count} of {} resource(s) with built-in RefPack.",
        index_entries.len()
    ));
    log(&format!(
        "Total resource data size (including padding): {}",
        bytes_to_human_readable(all_data_blocks.len())
    ));

    // Dynamic index header calculation
    let index_offset = current_offset;
    let index_entry_count = index_entries.len();
    let mut index_header_size: u32 = 4;
    let mut single_entry_size: u32 = 32;
    let mut index_type_main: u32 = 0;
    let mut common_type_id = 0u32;
    let mut common_group_id = 0u32;
    let mut common_instance_high = 0u32;

    if index_entry_count > 0 {
        let first = &index_entries[0];
        common_type_id = first.type_id;
        common_group_id = first.group_id;
        common_instance_high = (first.instance_id >> 32) as u32;

        if index_entries.iter().all(|e| e.type_id == common_type_id) {
            index_type_main |= 0x01;
            index_header_size += 4;
            single_entry_size -= 4;
        }
        if index_entries.iter().all(|e| e.group_id == common_group_id) {
            index_type_main |= 0x02;
            index_header_size += 4;
            single_entry_size -= 4;
        }
        if index_entries
            .iter()
            .all(|e| (e.instance_id >> 32) as u32 == common_instance_high)
        {
            index_type_main |= 0x04;
            index_header_size += 4;
            single_entry_size -= 4;
        }
        log(&format!("  DEBUG: Dynamic IndexTypeMain: 0x{index_type_main:X}"));
        if index_type_main & 0x01 != 0 {
            log(&format!("  DEBUG:   Common TypeId: 0x{common_type_id:X}"));
        }
        if index_type_main & 0x02 != 0 {
            log(&format!("  DEBUG:   Common GroupId: 0x{common_group_id:X}"));
        }
        if index_type_main & 0x04 != 0 {
            log(&format!(
                "  DEBUG:   Common Instance High: 0x{common_instance_high:X}"
            ));
        }
    }

    let index_size = index_header_size + index_entry_count as u32 * single_entry_size;
    log(&format!("  Calculated Index Size: {index_size} bytes"));
    log(&format!("  Number of Index Entries: {index_entry_count}"));
    log(&format!("  Index Offset: {index_offset} bytes"));

    // DBPF header (96 bytes)
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    let mut header: Vec<u8> = Vec::with_capacity(96);
    header.extend_from_slice(DBPF_SIGNATURE);
    for value in [
        DBPF_MAJOR_VERSION,
        DBPF_MINOR_VERSION,
        DBPF_USER_MAJOR_VERSION,
        DBPF_USER_MINOR_VERSION,
        0, // unknown 0x14 field
        now,
        now,
        DBPF_INDEX_MAJOR_VERSION,
        index_entry_count as u32,
        0, // old index offset
        index_size,
        0, // hole entry count
        0, // hole offset
        0, // hole size
        DBPF_INDEX_MINOR_VERSION,
        index_offset,
        0, // unknown 2.0 field
    ] {
        header.extend_from_slice(&value.to_le_bytes());
    }
    header.extend_from_slice(&[0u8; 24]);

    // Index data
    let mut index: Vec<u8> = Vec::new();
    index.extend_from_slice(&index_type_main.to_le_bytes());
    if index_type_main & 0x01 != 0 {
        index.extend_from_slice(&common_type_id.to_le_bytes());
    }
    if index_type_main & 0x02 != 0 {
        index.extend_from_slice(&common_group_id.to_le_bytes());
    }
    if index_type_main & 0x04 != 0 {
        index.extend_from_slice(&common_instance_high.to_le_bytes());
    }
    for entry in &index_entries {
        if index_type_main & 0x01 == 0 {
            index.extend_from_slice(&entry.type_id.to_le_bytes());
        }
        if index_type_main & 0x02 == 0 {
            index.extend_from_slice(&entry.group_id.to_le_bytes());
        }
        if index_type_main & 0x04 == 0 {
            index.extend_from_slice(&((entry.instance_id >> 32) as u32).to_le_bytes());
        }
        index.extend_from_slice(&(entry.instance_id as u32).to_le_bytes());
        index.extend_from_slice(&entry.chunk_offset.to_le_bytes());
        index.extend_from_slice(&(entry.disk_size | 0x8000_0000).to_le_bytes());
        index.extend_from_slice(&entry.mem_size.to_le_bytes());
        index.extend_from_slice(&entry.is_compressed_flag.to_le_bytes());
        index.extend_from_slice(&entry.unknown_word.to_le_bytes());
    }

    let mut file = fs::File::create(output_path)
        .map_err(|e| format!("Could not create {}: {e}", output_path.display()))?;
    file.write_all(&header)
        .and_then(|_| file.write_all(&all_data_blocks))
        .and_then(|_| file.write_all(&index))
        .map_err(|e| format!("Could not write {}: {e}", output_path.display()))?;

    log(&format!(
        "\nDBPF package '{}' successfully created.",
        output_path.display()
    ));
    let size = fs::metadata(output_path).map(|m| m.len() as usize).unwrap_or(0);
    log(&format!(
        "File size on disk: {}",
        bytes_to_human_readable(size)
    ));
    Ok(())
}

/// Load resources from a folder: files named S3_<type>_<group>_<instance>...
pub fn read_resources(folder_path: &Path) -> Vec<Resource> {
    let mut files: Vec<PathBuf> = Vec::new();
    collect_files(folder_path, &mut files);
    files.sort();
    // Read in parallel; order is preserved, so the resource list is
    // identical to the sequential version.
    let loaded = parallel_map(&files, |file_path| {
        let filename = file_path.file_name().and_then(|n| n.to_str())?;
        let (type_id, group_id, instance_id) = parse_resource_name(filename)?;
        let data = fs::read(file_path).ok()?;
        Some(Resource {
            type_id,
            group_id,
            instance_id,
            data,
            name: filename.to_string(),
        })
    });
    loaded.into_iter().flatten().collect()
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_files(&path, out);
            } else if path.is_file() {
                out.push(path);
            }
        }
    }
}

fn parse_resource_name(filename: &str) -> Option<(u32, u32, u64)> {
    // S3_([0-9A-Fa-f]{8})_([0-9A-Fa-f]{8})_([0-9A-Fa-f]{16})
    let bytes = filename.as_bytes();
    if bytes.len() < 3 + 8 + 1 + 8 + 1 + 16 {
        return None;
    }
    for start in 0..=bytes.len() - (3 + 8 + 1 + 8 + 1 + 16) {
        if &filename[start..start + 3] != "S3_" {
            continue;
        }
        let type_str = &filename[start + 3..start + 11];
        if filename.as_bytes()[start + 11] != b'_' {
            continue;
        }
        let group_str = &filename[start + 12..start + 20];
        if filename.as_bytes()[start + 20] != b'_' {
            continue;
        }
        let instance_str = &filename[start + 21..start + 37];
        if [type_str, group_str, instance_str]
            .iter()
            .all(|s| s.chars().all(|c| c.is_ascii_hexdigit()))
        {
            return Some((
                u32::from_str_radix(type_str, 16).ok()?,
                u32::from_str_radix(group_str, 16).ok()?,
                u64::from_str_radix(instance_str, 16).ok()?,
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_names() {
        assert_eq!(
            parse_resource_name("S3_2F7D0004_00000000_D4C492FE84FF892E_ATLAS_Build_00%%+IMAG.png"),
            Some((0x2F7D0004, 0, 0xD4C492FE84FF892E))
        );
        assert_eq!(parse_resource_name("readme.txt"), None);
    }

    #[test]
    fn write_package_header_and_index() {
        let dir = std::env::temp_dir().join("cloud-ui-dbpf-test");
        let _ = fs::create_dir_all(&dir);
        let output = dir.join("test.package");
        let resources = vec![
            Resource {
                type_id: 0x2F7D0004,
                group_id: 0,
                instance_id: 0x00000000D4C492FE,
                data: b"hello".to_vec(),
                name: "a".to_string(),
            },
            Resource {
                type_id: 0x2F7D0004,
                group_id: 0,
                instance_id: 0x00000000D4C492FF,
                data: b"world!".to_vec(),
                name: "b".to_string(),
            },
        ];
        let mut log = |_: &str| {};
        create_dbpf_package(&output, &resources, &mut log).unwrap();
        let bytes = fs::read(&output).unwrap();
        assert_eq!(&bytes[0..4], b"DBPF");
        let read_u32 = |offset: usize| {
            u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
        };
        assert_eq!(read_u32(4), 2); // major version
        assert_eq!(read_u32(36), 3); // index entry count (2 resources + _KEY name map)
        let index_offset = read_u32(64) as usize;
        // _KEY name map (34 bytes, RefPack-compressed and padded to 32)
        // + two 16-byte padded resources after the 96-byte header
        assert_eq!(index_offset, 96 + 32 + 32);
        // common group/instance-high promoted, type differs: flags 0x06
        assert_eq!(read_u32(index_offset), 0x06);
        // name map is the first resource, stored compressed
        assert_eq!(&bytes[96..98], &[0x10, 0xFB]);
        let index_size = read_u32(44) as usize;
        assert_eq!(bytes.len(), index_offset + index_size);
        let _ = fs::remove_file(&output);
    }
    #[test]
    fn compressible_resource_is_stored_compressed() {
        let dir = std::env::temp_dir().join("cloud-ui-dbpf-test");
        let _ = fs::create_dir_all(&dir);
        let output = dir.join("compressed.package");
        let data = b"<Window><ShadeColor>0xff7fad2d</ShadeColor></Window>".repeat(200);
        let resources = vec![Resource {
            type_id: 0x025C95B6,
            group_id: 0,
            instance_id: 0x1234,
            data: data.clone(),
            name: "S3_025C95B6_00000000_0000000000001234_Test%%+LAYO.layout".to_string(),
        }];
        let mut log = |_: &str| {};
        create_dbpf_package(&output, &resources, &mut log).unwrap();
        let bytes = fs::read(&output).unwrap();
        let read_u32 = |offset: usize| {
            u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
        };
        let index_offset = read_u32(64) as usize;
        // flags 0x06 (common group/instance-high), header 12 bytes;
        // second entry is the layout: type, instance low, offset,
        // disk size, mem size, compression flag.
        let entry = index_offset + 12 + 24;
        let disk_size = read_u32(entry + 12) & 0x7FFF_FFFF;
        let mem_size = read_u32(entry + 16);
        let flag = u16::from_le_bytes(bytes[entry + 20..entry + 22].try_into().unwrap());
        assert_eq!(mem_size as usize, data.len());
        assert!((disk_size as usize) < data.len() / 4, "disk {disk_size}");
        assert_eq!(flag, 0xFFFF);
        let _ = fs::remove_file(&output);
    }

    #[test]
    fn derive_names() {
        assert_eq!(
            derive_resource_name("S3_2F7D0004_00000000_D4C492FE84FF892E_ATLAS_Build_00%%+IMAG.png"),
            Some("ATLAS_Build_00".to_string())
        );
        assert_eq!(
            derive_resource_name("S3_025C95B6_00000000_0E7EF0D39A302EE9_GameLoadingScreen%%+LAYO.layout"),
            Some("GameLoadingScreen".to_string())
        );
        assert_eq!(derive_resource_name(""), None);
    }

    #[test]
    fn name_map_dedupes_instances() {
        let resources = vec![
            Resource { type_id: 1, group_id: 0, instance_id: 7, data: vec![], name: "First".into() },
            Resource { type_id: 2, group_id: 0, instance_id: 7, data: vec![], name: "Second".into() },
            Resource { type_id: 1, group_id: 0, instance_id: 8, data: vec![], name: "".into() },
        ];
        let mut log = |_: &str| {};
        let map = build_name_map(&resources, &mut log).unwrap();
        assert_eq!(map.type_id, NAME_MAP_TYPE_ID);
        assert_eq!(u32::from_le_bytes(map.data[4..8].try_into().unwrap()), 1);
        assert!(map.data.ends_with(b"First"));
    }
}
