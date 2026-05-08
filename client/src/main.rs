//! Interactive REPL client that sends NFS-like requests to the server over UDP.
//!
//! Binds an ephemeral port (port 0 = OS picks a free one) and sends each user
//! command as a single Request datagram. Waits synchronously for the server's
//! Response and prints the result. Intended for manual testing during development.

use std::io;
use std::io::Write;
use std::net::{SocketAddr, UdpSocket};

use common::{Request, Response, recv_msg, send_msg};

fn main() {
    println!("Team 'Arch BTW' Scheduler-based Distributed File Server");

    // Port 0 tells the OS to assign any available ephemeral port.
    let socket = UdpSocket::bind("127.0.0.1:0").expect("Failed to bind client socket");
    socket
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .expect("Failed to set read timeout");
    let server_addr: SocketAddr = "127.0.0.1:7878".parse().unwrap();

    println!(
        "Commands:\n - lookup <path>\n - create <path>\n - mkdir <path>\n - read <ino>\n - write <ino> <data>\n - ls <ino>\n - rm <path>\n - exit"
    );
    println!("Type 'exit' to quit");

    repl(&socket, &server_addr)
}

/// Read-Eval-Print Loop: parses user commands, sends them as protocol Requests,
/// and prints the server's Response. Uses splitn(3, ' ') so that the "write"
/// command can accept data with spaces (everything after the inode is the payload).
fn repl(socket: &UdpSocket, server_addr: &SocketAddr) {
    let stdin = io::stdin();
    let mut input = String::new();

    loop {
        print!("> ");
        let _ = io::stdout().flush();

        input.clear();
        stdin.read_line(&mut input).expect("Failed to read input.");

        let parts: Vec<&str> = input.trim().splitn(3, ' ').collect();
        if parts.is_empty() || parts[0].is_empty() {
            continue;
        }

        let request = match parts[0] {
            "exit" => {
                break;
            }
            "lookup" if parts.len() >= 2 => Request::Lookup {
                path: parts[1].to_string(),
            },
            "create" if parts.len() >= 2 => Request::Create {
                path: parts[1].to_string(),
            },
            "mkdir" if parts.len() >= 2 => Request::Mkdir {
                path: parts[1].to_string(),
            },
            "rm" if parts.len() >= 2 => Request::Unlink {
                path: parts[1].to_string(),
            },
            "read" if parts.len() >= 2 => {
                let ino: u32 = match parts[1].parse() {
                    Ok(v) => v,
                    Err(_) => {
                        println!("Usage: read <ino>");
                        continue;
                    }
                };
                // Always reads from offset 0, up to one block (4096 bytes).
                // Seeking and larger reads will be added in Sprint 3.
                Request::Read {
                    ino,
                    offset: 0,
                    size: 4096,
                }
            }
            "write" if parts.len() >= 3 => {
                let ino: u32 = match parts[1].parse() {
                    Ok(v) => v,
                    Err(_) => {
                        println!("Usage: write <ino> <data>");
                        continue;
                    }
                };
                Request::Write {
                    ino,
                    offset: 0,
                    data: parts[2].as_bytes().to_vec(),
                }
            }
            "ls" if parts.len() >= 2 => {
                let ino: u32 = match parts[1].parse() {
                    Ok(v) => v,
                    Err(_) => {
                        println!("Usage: ls <ino>");
                        continue;
                    }
                };
                Request::Readdir { ino }
            }
            _ => {
                println!("Unknown command: '{}'", parts[0]);
                continue;
            }
        };

        if send_msg(socket, server_addr, &request).is_err() {
            eprintln!("Failed to send to server");
            continue;
        }

        match recv_msg::<Response>(socket) {
            Ok((Response::Ok, _)) => println!("OK"),
            Ok((Response::Ino(ino), _)) => println!("inode: {}", ino),
            Ok((Response::Data(data), _)) => println!("{}", String::from_utf8_lossy(&data)),
            Ok((Response::DirEntries(entries), _)) => {
                for (ino, name) in entries {
                    println!("  {} (ino {})", name, ino);
                }
            }
            Ok((Response::Written(n), _)) => println!("wrote {} bytes", n),
            Ok((Response::Error(msg), _)) => println!("error: {}", msg),
            Err(e) => {
                eprintln!("Failed to receive from server: {}", e);
            }
        }
    }
}
