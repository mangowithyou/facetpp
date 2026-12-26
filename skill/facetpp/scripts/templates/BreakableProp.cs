using UnityEngine;

/// Shootable, Movable & Breakable Prop for Unity Shooting Games.
/// Uses real Rigidbody physics, knockback impulses, debris TTL, and optional chain explosions.
[RequireComponent(typeof(Rigidbody))]
public class BreakableProp : MonoBehaviour
{
    public float maxHp = 35f;
    public bool isExplosive = false;
    public float explosionRadius = 5.5f;
    public float explosionForce = 550f;
    public GameObject[] fractureChunks;
    public float debrisTtl = 5f;

    private float _hp;
    private bool _broken;
    private Rigidbody _rb;

    void Awake()
    {
        _hp = maxHp;
        _rb = GetComponent<Rigidbody>();
        _rb.sleepThreshold = 0.08f;
    }

    public void OnBulletHit(float damage, Vector3 hitPos, Vector3 hitDir, float impulse = 7f)
    {
        if (_broken) return;
        _rb.AddForceAtPosition(hitDir.normalized * impulse, hitPos, ForceMode.Impulse);
        _hp -= damage;
        if (_hp <= 0f) Shatter(hitPos, hitDir);
    }

    void Shatter(Vector3 hitPos, Vector3 hitDir)
    {
        if (_broken) return;
        _broken = true;

        if (isExplosive)
        {
            Collider[] cols = Physics.OverlapSphere(hitPos, explosionRadius);
            foreach (var c in cols)
            {
                if (c.gameObject == gameObject) continue;
                Rigidbody crb = c.attachedRigidbody;
                if (crb != null) crb.AddExplosionForce(explosionForce, hitPos, explosionRadius, 1.2f);
                var bp = c.GetComponent<BreakableProp>();
                if (bp != null) bp.OnBulletHit(85f, c.transform.position, (c.transform.position - hitPos).normalized, 0f);
            }
        }

        if (fractureChunks != null)
        {
            foreach (var chunk in fractureChunks)
            {
                if (chunk == null) continue;
                chunk.transform.SetParent(null);
                chunk.SetActive(true);
                var crb = chunk.GetComponent<Rigidbody>() ?? chunk.AddComponent<Rigidbody>();
                crb.AddForce(hitDir.normalized * Random.Range(2f, 6f) + Random.insideUnitSphere * 3f + Vector3.up * 2f, ForceMode.Impulse);
                Destroy(chunk, debrisTtl);
            }
        }
        Destroy(gameObject);
    }
}
