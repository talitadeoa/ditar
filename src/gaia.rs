//! Ponte opcional com o `gaia serve`: manda o texto como um turno.
//!
//! O ditado nao precisa da Gaia (o texto vai para o app em foco), mas quando
//! `gaia_url` esta no config a mesma fala vira uma pergunta ao agente. A
//! resposta nao volta para a tela: quem conversa com a Gaia e o painel/TUI
//! (o `run_finished` sai no SSE). Aqui o objetivo e so disparar.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use crate::config::Config;

pub fn enviar(cfg: &Config, texto: &str) -> Result<(), String> {
    let url = cfg.gaia_url.trim_end_matches('/');
    let (host_porta, caminho_base, https) = decompor(url)?;
    if https {
        return Err("gaia_url https nao suportado (use http no tailnet/IP local)".into());
    }
    let corpo = format!("{{\"text\":{}}}", json_string(texto));
    let mut pedido = format!(
        "POST {caminho_base}/turn HTTP/1.1\r\nHost: {host_porta}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n",
        corpo.len()
    );
    if !cfg.gaia_token.is_empty() {
        pedido.push_str(&format!("Authorization: Bearer {}\r\n", cfg.gaia_token));
    }
    pedido.push_str("\r\n");
    pedido.push_str(&corpo);

    let mut stream =
        TcpStream::connect(&host_porta).map_err(|e| format!("conexao com {host_porta}: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    stream
        .write_all(pedido.as_bytes())
        .map_err(|e| format!("envio: {e}"))?;
    let mut resposta = String::new();
    let _ = stream.read_to_string(&mut resposta);
    if resposta.starts_with("HTTP/1.1 202") || resposta.starts_with("HTTP/1.0 202") {
        Ok(())
    } else {
        let linha = resposta.lines().next().unwrap_or("(sem resposta)");
        Err(format!("servidor respondeu {linha}"))
    }
}

/// `http://host:porta/base` -> (`host:porta`, `/base`, https?)
fn decompor(url: &str) -> Result<(String, String, bool), String> {
    let (esquema, resto) = url
        .split_once("://")
        .ok_or_else(|| format!("gaia_url invalida: {url}"))?;
    let https = esquema == "https";
    if esquema != "http" && !https {
        return Err(format!("esquema nao suportado: {esquema}"));
    }
    let (host, caminho) = match resto.find('/') {
        Some(i) => (&resto[..i], &resto[i..]),
        None => (resto, ""),
    };
    let host_porta = if host.contains(':') {
        host.to_string()
    } else {
        format!("{host}:80")
    };
    Ok((host_porta, caminho.to_string(), https))
}

fn json_string(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len() + 2);
    saida.push('"');
    for c in texto.chars() {
        match c {
            '"' => saida.push_str("\\\""),
            '\\' => saida.push_str("\\\\"),
            '\n' => saida.push_str("\\n"),
            '\r' => saida.push_str("\\r"),
            '\t' => saida.push_str("\\t"),
            c if (c as u32) < 0x20 => saida.push_str(&format!("\\u{:04x}", c as u32)),
            c => saida.push(c),
        }
    }
    saida.push('"');
    saida
}
