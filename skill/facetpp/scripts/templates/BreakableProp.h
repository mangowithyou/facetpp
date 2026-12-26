#pragma once

#include "CoreMinimal.h"
#include "GameFramework/Actor.h"
#include "BreakableProp.generated.h"

class UStaticMeshComponent;

UCLASS()
class FACETPP_API ABreakableProp : public AActor
{
    GENERATED_BODY()

public:
    ABreakableProp();

    UPROPERTY(VisibleAnywhere, BlueprintReadOnly, Category = "Physics")
    UStaticMeshComponent* Mesh;

    UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Damage")
    float Health = 100.0f;

    UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Physics")
    float ImpulseScale = 600.0f;

    UFUNCTION(BlueprintCallable, Category = "Damage")
    void ApplyBulletImpact(const FVector& HitPoint, const FVector& ShotDir, float Damage);

protected:
    bool bBroken = false;
    void Shatter(const FVector& HitPoint);
};
