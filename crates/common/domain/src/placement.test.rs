use super::*;

#[test]
fn one_scheduler_and_one_tenant_never_fill_a_node_s_queue_alone() {
    let bounds = TicketBounds::default();
    assert!(bounds.tickets_per_scheduler < bounds.tickets);
    assert!(bounds.tickets_per_tenant < bounds.tickets_per_scheduler);
    assert!(bounds.offers_per_turn <= bounds.live_offers);
    assert!(bounds.offer_jitter < bounds.offer_ttl);
    assert!(bounds.offer_ttl < bounds.ticket_ttl);
}
