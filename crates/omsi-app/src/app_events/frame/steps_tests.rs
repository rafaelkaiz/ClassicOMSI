use super::*;

#[test]
fn ticketless_fares_do_not_count_as_tickets_sold_in_career() {
    let mut career = omsi_career::career::Career::default();
    let mut humans = crate::humans::Humans {
        sim: omsi_sim::people::PeopleSim::new(std::path::Path::new("/nonexistent"), 200),
    };
    humans.sim.ticket_cash = 3.5;
    humans.sim.fares_no_ticket = 1;
    assert_eq!(humans.tickets_sold, 0);

    career_from_humans(&mut career, &humans);
    assert_eq!(career.tickets.0, 0, "tickets sold in career remains 0");
    assert_eq!(
        career.tickets.1, 3.5,
        "cash collected from ticketless fare is recorded"
    );
    assert_eq!((humans.tickets_sold, humans.ticket_cash as f64), (0, 3.5));
    assert!(
        humans.sim.take_sales().is_empty(),
        "take_sales queue for plugins is empty on ticketless fares"
    );
}
