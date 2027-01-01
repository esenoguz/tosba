use super::*;

// Do not log frames: the public roster, photos and history may contain real data.
async fn reply(ws: &mut Socket) -> Result<Reply> {
    loop {
        let frame = ws.next().await.ok_or_else(|| anyhow!("EOF"))??;
        match frame {
            Message::Text(text) => {
                return serde_json::from_str(&text).map_err(|_| anyhow!("Invalid SES reply"));
            }
            Message::Close(_) => return Err(anyhow!("Connection closed")),
            _ => {}
        }
    }
}

// A Spaces reply separates the old room's queued events from the new roster
// and history. No private data may arrive while still in the public room.
async fn from_public(
    ws: &mut Socket,
    marker: &str,
    owner: &str,
    denied: bool,
) -> Result<(i64, Vec<Space>)> {
    let mut notice = false;
    loop {
        match reply(ws).await? {
            Reply::Chat(_, body) => ensure!(body != marker, "Private chat reached public space"),
            Reply::Photos(rows) => ensure!(
                !rows.iter().any(|(name, _)| name == owner),
                "Private photo reached public space"
            ),
            Reply::Notice(_) => notice = true,
            Reply::Spaces { active, items } => {
                ensure!(notice == denied, "Unexpected switch notice state");
                return Ok((active, items));
            }
            _ => {}
        }
    }
}

async fn member(name: &str, marker: &str, owner: &str) -> Result<Socket> {
    let (mut ws, _, _, _) = register_test(name).await?;
    ws.send(json(&Request::Spaces)).await?;
    let (active, items) = from_public(&mut ws, marker, owner, false).await?;
    ensure!(active == 1 && items.len() == 1 && items[0].id == 1);
    Ok(ws)
}

async fn private_history(
    ws: &mut Socket,
    owner: &str,
    guest: &str,
    marker: &str,
    photo: &str,
) -> Result<()> {
    let (mut history, mut roster, mut picture) = (false, false, false);
    while !(history && roster && picture) {
        match reply(ws).await? {
            Reply::Chat(name, body) => {
                ensure!(
                    name == owner && body == marker && !history,
                    "Unexpected private history"
                );
                history = true;
            }
            Reply::Users(users) => {
                ensure!(
                    users.len() == 2
                        && [owner, guest]
                            .iter()
                            .all(|n| users.iter().any(|u| u.name == *n)),
                    "Unexpected private roster"
                );
                roster = true;
            }
            Reply::Photos(rows) => {
                ensure!(
                    rows.iter()
                        .any(|(name, data)| name == owner && data == photo),
                    "Photo mismatch"
                );
                picture = true;
            }
            Reply::Notice(_) | Reply::Spaces { .. } => return Err(anyhow!("Private sync failed")),
            _ => {}
        }
    }
    Ok(())
}

#[tokio::test]
#[ignore = "Registers three disposable accounts and creates one private SES space"]
async fn spaces_isolation() -> Result<()> {
    let prefix = test_prefix();
    let owner = format!("{prefix}A");
    let guest = format!("{prefix}B");
    let space_name = format!("{prefix}S");
    let marker = format!("{prefix}-private");
    let photo = "A".repeat(16384);
    timeout(Duration::from_secs(45), async {
        let mut a = member(&owner, &marker, &owner).await?;
        let mut b = member(&guest, &marker, &owner).await?;
        let mut c = member(&format!("{prefix}C"), &marker, &owner).await?;
        a.send(json(&Request::CreateSpace(space_name.clone()))).await?;
        let (id, spaces) = from_public(&mut a, &marker, &owner, false).await?;
        ensure!(id > 1);
        let space = spaces.iter().find(|s| s.id == id && s.name == space_name)
            .ok_or_else(|| anyhow!("Created space not found"))?;
        ensure!(space.invite.len() == 24);
        // Confirm private membership before sending any synthetic content.
        match reply(&mut a).await? {
            Reply::Users(users) => ensure!(users.len() == 1 && users[0].name == owner),
            _ => return Err(anyhow!("New space is not empty")),
        }
        a.send(json(&Request::Chat(marker.clone()))).await?;
        a.send(json(&Request::Photo(photo.clone()))).await?;
        ensure!(matches!(reply(&mut a).await?, Reply::Chat(name,body) if name == owner && body == marker));
        ensure!(matches!(reply(&mut a).await?, Reply::Photos(rows) if rows.iter().any(|(name,data)| name == &owner && data == &photo)));

        b.send(json(&Request::JoinSpace(space.invite.clone()))).await?;
        let (active, _) = from_public(&mut b, &marker, &owner, false).await?;
        ensure!(active == id);
        private_history(&mut b, &owner, &guest, &marker, &photo).await?;

        c.send(json(&Request::SwitchSpace(id))).await?;
        let (active, items) = from_public(&mut c, &marker, &owner, true).await?;
        ensure!(active == 1 && items.iter().all(|s| s.id != id), "Non-member entered private space");

        b.send(json(&Request::SwitchSpace(1))).await?;
        ensure!(matches!(reply(&mut b).await?, Reply::Spaces {active:1,..}));
        b.send(json(&Request::SwitchSpace(id))).await?;
        let (active, _) = from_public(&mut b, &marker, &owner, false).await?;
        ensure!(active == id);
        private_history(&mut b, &owner, &guest, &marker, &photo).await?;
        a.close(None).await?;
        b.close(None).await?;
        c.close(None).await?;
        Ok::<(),anyhow::Error>(())
    }).await?
}
