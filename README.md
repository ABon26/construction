# Construction

Planning of construction work at home: https://construction.bonhage.nl

Projects and rooms, tasks with dates and hours, links between tasks with a flow diagram, buy and hire lists, note links and a
calendar link for Proton. Only for one user, behind the same sign-in as the dashboard.

## Put it on the server (once)

Do the steps in this order. Merge the pull requests of `bonhage-dashboard` and `bonhage-notes` first.

1. Update the dashboard, so the sign-in knows the new address:

       ~/bonhage-dashboard/update.sh

2. Get the program. Like the other apps the server needs its own read-only deploy key for this repository; then:

       cd ~ && git clone <this repository> construction

3. Make one secret key and put the same line in three `.env` files (they are never committed):

       key="CONSTRUCTION_KEY=$(openssl rand -hex 24)"
       echo "$key" >> ~/construction/.env
       echo "$key" >> ~/bonhage-dashboard/.env
       echo "$key" >> ~/bonhage-notes/.env

4. Add the block in `deploy/Caddyfile-block` to `~/oefentuin/Caddyfile` and reload Caddy the way you did for the other apps.

5. Start the apps. `--force-recreate` makes the two others read the new key:

       ~/construction/update.sh
       ~/bonhage-notes/update.sh
       cd ~/bonhage-notes && docker compose up -d --force-recreate
       cd ~/bonhage-dashboard && docker compose up -d --force-recreate dashboard

6. Open https://construction.bonhage.nl. For Proton Calendar: open "Proton Calendar link" at the bottom of the page.

## Later updates

    ~/construction/update.sh
